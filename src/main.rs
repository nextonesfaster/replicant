mod limits;

use std::{
    io::{self, Write},
    process::ExitCode,
};

use clap::{ArgGroup, Parser, ValueEnum};
use replicant_regex::{
    CompareError, CompareOptions, Comparison, CompileOptions, Containment, DfaKind, Pattern,
    Relation, Side,
};
use serde::Serialize;

use limits::{Limit, parse_size_limit, parse_state_limit};

const HELP_HEADER: &str = concat!("replicant ", env!("CARGO_PKG_VERSION"));

const ABOUT: &str = "Compare regular expressions and find a shortest counterexample";

const LONG_ABOUT: &str =
    "Compare two regular expressions using whole-string matching on UTF-8 strings.

If they differ, print a shortest string matched by exactly one pattern and
identify which pattern matches it. Length is measured in UTF-8 bytes.

--relation reports how the patterns' languages relate: their containment
(equal, subset, superset, or incomparable), whether they are disjoint, and a
shortest string matched by the left but not the right, by the right but not
the left, and by both. Use --subset or --disjoint to check one property; these
stop at the first counterexample. A passing --subset also reports a shortest
string matched by RIGHT but not LEFT, or none if the patterns are equal.

Memory limits accept bytes or units such as KB, MB, KiB, and MiB (case-sensitive).
Use 'none' to disable a limit. A value of 0 sets a zero limit.

By default (--dfa auto), if a pattern's full DFA exceeds the DFA or
determinization limit, vk falls back to a lazy DFA that builds only the states
the comparison reaches. Its cache is bounded by the DFA limit. --dfa full
reports the limit instead, and --dfa lazy skips the full DFA.

Exit status is 0 if the patterns are equivalent (or the checked property holds
with --subset or --disjoint), 1 if not, and 2 on error.

Use '--' before patterns that begin with a hyphen.";

#[derive(Parser)]
#[command(
    name = "vk",
    version,
    before_help = HELP_HEADER,
    about = ABOUT,
    long_about = LONG_ABOUT,
    group(ArgGroup::new("mode").multiple(false)),
)]
struct Cli {
    /// Left regular expression
    #[arg(value_name = "LEFT")]
    left: String,
    /// Right regular expression
    #[arg(value_name = "RIGHT")]
    right: String,
    /// Report the containment, disjointness, and an example of each region
    #[arg(long, group = "mode")]
    relation: bool,
    /// Check that every string matched by LEFT is matched by RIGHT
    #[arg(long, group = "mode")]
    subset: bool,
    /// Check that no string is matched by both patterns
    #[arg(long, group = "mode")]
    disjoint: bool,
    /// Print the result as JSON
    #[arg(long)]
    json: bool,
    /// NFA size limit (default: 10MiB)
    #[arg(short = 'n', long = "nfa-limit", value_name = "SIZE", value_parser = parse_size_limit)]
    nfa_size_limit: Option<Limit>,
    /// DFA size limit, also bounding the lazy DFA cache (default: 10MiB)
    #[arg(short = 'd', long = "dfa-limit", value_name = "SIZE", value_parser = parse_size_limit)]
    dfa_size_limit: Option<Limit>,
    /// Auxiliary memory limit for full DFA construction (default: 10MiB)
    #[arg(short = 't', long = "determinize-limit", value_name = "SIZE", value_parser = parse_size_limit)]
    determinize_size_limit: Option<Limit>,
    /// Kind of DFA to compile patterns to
    #[arg(long, value_enum, value_name = "KIND", default_value_t = DfaArg::Auto)]
    dfa: DfaArg,
    /// Maximum distinct DFA state pairs, including the initial pair (default: 100000)
    #[arg(short = 's', long = "state-limit", value_name = "COUNT", value_parser = parse_state_limit)]
    state_pair_limit: Option<Limit>,
}

#[derive(Clone, Copy, ValueEnum)]
enum DfaArg {
    /// Build full DFAs; exceeding a size limit is an error
    Full,
    /// Build full DFAs, falling back to lazy DFAs when they exceed a size limit
    Auto,
    /// Build lazy DFAs only, skipping the full DFAs
    Lazy,
}

impl From<DfaArg> for DfaKind {
    fn from(arg: DfaArg) -> Self {
        match arg {
            DfaArg::Full => Self::Full,
            DfaArg::Auto => Self::Auto,
            DfaArg::Lazy => Self::Lazy,
        }
    }
}

#[derive(Serialize)]
struct ComparisonOutput<'a> {
    equivalent: bool,
    counterexample: Option<&'a str>,
    matches: Option<&'a str>,
}

#[derive(Serialize)]
struct RelationOutput<'a> {
    containment: &'a str,
    disjoint: bool,
    left_minus_right: Option<&'a str>,
    right_minus_left: Option<&'a str>,
    intersection: Option<&'a str>,
}

#[derive(Serialize)]
struct CheckOutput<'a> {
    holds: bool,
    counterexample: Option<&'a str>,
    /// Present for a passing subset check: an example in the right minus the
    /// left, or `null` if the patterns are equal.
    #[serde(skip_serializing_if = "Option::is_none")]
    right_minus_left: Option<Option<&'a str>>,
    /// Present instead of `right_minus_left` if its search failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    right_minus_left_error: Option<&'a str>,
}

/// For a passing subset check, a shortest string in the right minus the left
/// (`None` if the patterns are equal), or the error that stopped the search.
type Addition = Result<Option<String>, String>;

/// A result to print, in both formats, and the exit code to return.
struct Report {
    text: String,
    json: String,
    code: ExitCode,
}

fn main() -> ExitCode {
    let args = Cli::parse();
    match run(args) {
        Ok(code) => code,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "vk: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(args: Cli) -> Result<ExitCode, String> {
    // Unlike the library, the CLI defaults to `auto`: an answer is more useful
    // than an early error, and the slower matching it can cause does not apply
    // here.
    let mut compile_options = CompileOptions::new().dfa_kind(args.dfa.into());
    if let Some(Limit(bytes)) = args.nfa_size_limit {
        compile_options = compile_options.nfa_size_limit(bytes);
    }
    if let Some(Limit(bytes)) = args.dfa_size_limit {
        compile_options = compile_options.dfa_size_limit(bytes);
    }
    if let Some(Limit(bytes)) = args.determinize_size_limit {
        compile_options = compile_options.determinize_size_limit(bytes);
    }
    let mut compare_options = CompareOptions::new();
    if let Some(Limit(pairs)) = args.state_pair_limit {
        compare_options = compare_options.state_pair_limit(pairs);
    }
    let left = Pattern::with_options(&args.left, &compile_options)
        .map_err(|error| format!("left pattern: {error}"))?;
    let right = Pattern::with_options(&args.right, &compile_options)
        .map_err(|error| format!("right pattern: {error}"))?;

    let options = &compare_options;
    let report = if args.relation {
        relation_report(
            &left
                .relate_with_options(&right, options)
                .map_err(|e| e.to_string())?,
        )?
    } else if args.subset {
        let example = left
            .shortest_difference_with_options(&right, options)
            .map_err(|e| e.to_string())?;
        // When the subset holds, also report what the right pattern adds.
        // This needs a second search, run with the patterns swapped so that
        // it stops at the first example. A failure here does not undo the
        // proven subset.
        let addition = example.is_none().then(|| {
            right
                .shortest_difference_with_options(&left, options)
                .map_err(|error| swap_sides(error).to_string())
        });
        check_report(
            example.as_deref(),
            "subset",
            "not a subset",
            "left minus right",
            addition.as_ref(),
        )?
    } else if args.disjoint {
        let example = left
            .shortest_intersection_with_options(&right, options)
            .map_err(|e| e.to_string())?;
        check_report(
            example.as_deref(),
            "disjoint",
            "not disjoint",
            "intersection",
            None,
        )?
    } else {
        comparison_report(
            &left
                .compare_with_options(&right, options)
                .map_err(|e| e.to_string())?,
        )?
    };

    let mut stdout = io::stdout().lock();
    let output = if args.json {
        &report.json
    } else {
        &report.text
    };
    writeln!(stdout, "{output}").map_err(|error| format!("could not write output: {error}"))?;
    Ok(report.code)
}

fn to_json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("could not write JSON output: {error}"))
}

fn comparison_report(result: &Comparison) -> Result<Report, String> {
    let (input, side) = match result {
        Comparison::Equivalent => (None, None),
        Comparison::Different(example) => {
            let side = match example.matched_by {
                Side::Left => "left",
                Side::Right => "right",
            };
            (Some(example.input.as_str()), Some(side))
        }
    };
    let text = match (input, side) {
        (Some(input), Some(side)) => {
            format!("different\ncounterexample: {input:?}\nmatches: {side}")
        }
        _ => "equivalent".to_owned(),
    };
    let json = to_json(&ComparisonOutput {
        equivalent: input.is_none(),
        counterexample: input,
        matches: side,
    })?;
    let code = if input.is_none() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    Ok(Report { text, json, code })
}

fn relation_report(relation: &Relation) -> Result<Report, String> {
    let containment = relation.containment();
    let name = match containment {
        Containment::Equal => "equal",
        Containment::Subset => "subset",
        Containment::Superset => "superset",
        Containment::Incomparable => "incomparable",
    };
    let example = |input: &Option<String>| match input {
        Some(input) => format!("{input:?}"),
        None => "none".to_owned(),
    };
    let text = format!(
        "containment: {name}\ndisjoint: {}\nleft minus right: {}\nright minus left: {}\nintersection: {}",
        if relation.is_disjoint() { "yes" } else { "no" },
        example(&relation.left_minus_right),
        example(&relation.right_minus_left),
        example(&relation.intersection),
    );
    let json = to_json(&RelationOutput {
        containment: name,
        disjoint: relation.is_disjoint(),
        left_minus_right: relation.left_minus_right.as_deref(),
        right_minus_left: relation.right_minus_left.as_deref(),
        intersection: relation.intersection.as_deref(),
    })?;
    let code = if containment == Containment::Equal {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    Ok(Report { text, json, code })
}

/// Reports a property that holds exactly when `counterexample` is `None`.
///
/// `addition` is reported for a passing subset check.
fn check_report(
    counterexample: Option<&str>,
    holds: &str,
    fails: &str,
    region: &str,
    addition: Option<&Addition>,
) -> Result<Report, String> {
    let mut text = match counterexample {
        None => holds.to_owned(),
        Some(input) => format!("{fails}\n{region}: {input:?}"),
    };
    match addition {
        None => {}
        Some(Ok(Some(input))) => text.push_str(&format!("\nright minus left: {input:?}")),
        Some(Ok(None)) => text.push_str("\nright minus left: none"),
        Some(Err(error)) => text.push_str(&format!("\nright minus left: unknown ({error})")),
    }
    let json = to_json(&CheckOutput {
        holds: counterexample.is_none(),
        counterexample,
        right_minus_left: addition
            .and_then(|addition| addition.as_ref().ok().map(Option::as_deref)),
        right_minus_left_error: addition
            .and_then(|addition| addition.as_ref().err().map(String::as_str)),
    })?;
    let code = if counterexample.is_none() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    Ok(Report { text, json, code })
}

/// Corrects the pattern named in an error from a search with the patterns
/// swapped.
fn swap_sides(error: CompareError) -> CompareError {
    match error {
        CompareError::CacheLimitExceeded { side, limit } => CompareError::CacheLimitExceeded {
            side: match side {
                Side::Left => Side::Right,
                Side::Right => Side::Left,
            },
            limit,
        },
        error => error,
    }
}
