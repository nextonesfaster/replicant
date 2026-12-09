//! The web interface's view of Replicant, independent of WebAssembly.
//!
//! Requests and results are plain serde types so that the logic can be tested
//! natively; `lib.rs` only converts them to and from JSON strings.

use replicant_regex::{
    CompareError, CompareOptions, Comparison, CompileOptions, Containment, DfaKind, Pattern, Side,
};
use serde::{Deserialize, Serialize};

/// The library's default limits, so the interface does not hard-code them.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Defaults {
    pub nfa_limit: Option<usize>,
    pub dfa_limit: Option<usize>,
    pub determinize_limit: Option<usize>,
    pub state_limit: Option<usize>,
}

impl Defaults {
    pub fn new() -> Self {
        let compile = CompileOptions::new();
        Self {
            nfa_limit: compile.get_nfa_size_limit(),
            dfa_limit: compile.get_dfa_size_limit(),
            determinize_limit: compile.get_determinize_size_limit(),
            state_limit: CompareOptions::new().get_state_pair_limit(),
        }
    }
}

impl Default for Defaults {
    fn default() -> Self {
        Self::new()
    }
}

/// The kind of DFA to compile patterns to.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Dfa {
    Full,
    Auto,
    Lazy,
}

/// How to compile both patterns. A `None` limit disables that limit.
#[derive(Debug, Deserialize)]
pub struct CompileRequest {
    pub left: String,
    pub right: String,
    pub dfa: Dfa,
    pub nfa_limit: Option<usize>,
    pub dfa_limit: Option<usize>,
    pub determinize_limit: Option<usize>,
}

/// What to compare.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Compare,
    Relation,
    Subset,
    Disjoint,
}

/// A comparison of the compiled patterns. A `None` limit disables it.
#[derive(Debug, Deserialize)]
pub struct CompareRequest {
    pub mode: Mode,
    pub state_limit: Option<usize>,
}

/// The state of one compiled pattern.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PatternReport {
    /// Why the pattern failed to compile, if it did.
    pub error: Option<String>,
    /// Whether the pattern was compiled to a lazy DFA.
    pub lazy: bool,
    /// Whether the pattern matches the test string, if one was given and the
    /// pattern compiled.
    pub test_match: Option<bool>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PatternsReport {
    pub left: PatternReport,
    pub right: PatternReport,
}

/// For a passing subset check, what the right pattern adds.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Addition {
    /// A shortest string matched by the right pattern but not the left.
    Found { input: String },
    /// The patterns are equal.
    None,
    /// The search exceeded a limit; the subset still holds.
    Unknown { reason: String },
}

/// The result of a comparison, mirroring the CLI's JSON output.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Outcome {
    Compare {
        equivalent: bool,
        counterexample: Option<String>,
        matches: Option<&'static str>,
    },
    Relation {
        containment: &'static str,
        disjoint: bool,
        left_minus_right: Option<String>,
        right_minus_left: Option<String>,
        intersection: Option<String>,
    },
    Subset {
        holds: bool,
        counterexample: Option<String>,
        addition: Option<Addition>,
    },
    Disjoint {
        holds: bool,
        counterexample: Option<String>,
    },
    /// The comparison could not be completed within the limits.
    Error { message: String },
}

/// Two compiled patterns, reused while only the test string or mode changes.
pub struct Session {
    left: Result<Pattern, String>,
    right: Result<Pattern, String>,
}

impl Session {
    pub fn new(request: &CompileRequest) -> Self {
        let options = CompileOptions::new()
            .nfa_size_limit(request.nfa_limit)
            .dfa_size_limit(request.dfa_limit)
            .determinize_size_limit(request.determinize_limit)
            .dfa_kind(match request.dfa {
                Dfa::Full => DfaKind::Full,
                Dfa::Auto => DfaKind::Auto,
                Dfa::Lazy => DfaKind::Lazy,
            });
        let compile = |pattern: &str| {
            Pattern::with_options(pattern, &options).map_err(|error| error.to_string())
        };
        Self {
            left: compile(&request.left),
            right: compile(&request.right),
        }
    }

    pub fn patterns(&self, test: Option<&str>) -> PatternsReport {
        let report = |pattern: &Result<Pattern, String>| match pattern {
            Ok(pattern) => PatternReport {
                error: None,
                lazy: pattern.is_lazy(),
                test_match: test.map(|input| pattern.is_match(input)),
            },
            Err(error) => PatternReport {
                error: Some(error.clone()),
                lazy: false,
                test_match: None,
            },
        };
        PatternsReport {
            left: report(&self.left),
            right: report(&self.right),
        }
    }

    /// Compares the patterns, or returns `None` if either failed to compile.
    pub fn compare(&self, request: &CompareRequest) -> Option<Outcome> {
        let (Ok(left), Ok(right)) = (&self.left, &self.right) else {
            return None;
        };
        let options = CompareOptions::new().state_pair_limit(request.state_limit);
        let outcome = match request.mode {
            Mode::Compare => compare(left, right, &options),
            Mode::Relation => relate(left, right, &options),
            Mode::Subset => subset(left, right, &options),
            Mode::Disjoint => disjoint(left, right, &options),
        };
        Some(outcome.unwrap_or_else(|error| Outcome::Error {
            message: error.to_string(),
        }))
    }
}

type Result<T, E = CompareError> = std::result::Result<T, E>;

fn compare(left: &Pattern, right: &Pattern, options: &CompareOptions) -> Result<Outcome> {
    Ok(match left.compare_with_options(right, options)? {
        Comparison::Equivalent => Outcome::Compare {
            equivalent: true,
            counterexample: None,
            matches: None,
        },
        Comparison::Different(example) => Outcome::Compare {
            equivalent: false,
            counterexample: Some(example.input),
            matches: Some(side_name(example.matched_by)),
        },
    })
}

fn relate(left: &Pattern, right: &Pattern, options: &CompareOptions) -> Result<Outcome> {
    let relation = left.relate_with_options(right, options)?;
    Ok(Outcome::Relation {
        containment: match relation.containment() {
            Containment::Equal => "equal",
            Containment::Subset => "subset",
            Containment::Superset => "superset",
            Containment::Incomparable => "incomparable",
        },
        disjoint: relation.is_disjoint(),
        left_minus_right: relation.left_minus_right,
        right_minus_left: relation.right_minus_left,
        intersection: relation.intersection,
    })
}

fn subset(left: &Pattern, right: &Pattern, options: &CompareOptions) -> Result<Outcome> {
    let counterexample = left.shortest_difference_with_options(right, options)?;
    // As in the CLI: when the subset holds, a second search with the patterns
    // swapped finds what the right pattern adds. Its failure does not undo
    // the proven subset.
    let addition = counterexample.is_none().then(|| {
        match right.shortest_difference_with_options(left, options) {
            Ok(Some(input)) => Addition::Found { input },
            Ok(None) => Addition::None,
            Err(error) => Addition::Unknown {
                reason: swap_sides(error).to_string(),
            },
        }
    });
    Ok(Outcome::Subset {
        holds: counterexample.is_none(),
        counterexample,
        addition,
    })
}

fn disjoint(left: &Pattern, right: &Pattern, options: &CompareOptions) -> Result<Outcome> {
    let counterexample = left.shortest_intersection_with_options(right, options)?;
    Ok(Outcome::Disjoint {
        holds: counterexample.is_none(),
        counterexample,
    })
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn session(left: &str, right: &str) -> Session {
        let defaults = Defaults::new();
        Session::new(&CompileRequest {
            left: left.to_owned(),
            right: right.to_owned(),
            dfa: Dfa::Auto,
            nfa_limit: defaults.nfa_limit,
            dfa_limit: defaults.dfa_limit,
            determinize_limit: defaults.determinize_limit,
        })
    }

    fn run(left: &str, right: &str, mode: Mode) -> Outcome {
        session(left, right)
            .compare(&CompareRequest {
                mode,
                state_limit: Defaults::new().state_limit,
            })
            .unwrap()
    }

    fn json(outcome: &Outcome) -> String {
        serde_json::to_string(outcome).unwrap()
    }

    #[test]
    fn defaults_come_from_the_library() {
        let defaults = Defaults::new();
        assert_eq!(defaults.dfa_limit, Some(10 * (1 << 20)));
        assert_eq!(defaults.state_limit, Some(100_000));
    }

    #[test]
    fn compare_matches_the_cli_json() {
        assert_eq!(
            json(&run("a(b|c)", "a(b|c)*", Mode::Compare)),
            r#"{"mode":"compare","equivalent":false,"counterexample":"a","matches":"right"}"#
        );
        assert_eq!(
            json(&run("ab|ac", "a(b|c)", Mode::Compare)),
            r#"{"mode":"compare","equivalent":true,"counterexample":null,"matches":null}"#
        );
    }

    #[test]
    fn relation_reports_each_region() {
        assert_eq!(
            json(&run("ab", "ab|ac", Mode::Relation)),
            concat!(
                r#"{"mode":"relation","containment":"subset","disjoint":false,"#,
                r#""left_minus_right":null,"right_minus_left":"ac","intersection":"ab"}"#
            )
        );
    }

    #[test]
    fn subset_reports_what_the_right_pattern_adds() {
        assert_eq!(
            json(&run("ab", "ab|ac", Mode::Subset)),
            r#"{"mode":"subset","holds":true,"counterexample":null,"addition":{"status":"found","input":"ac"}}"#
        );
        assert_eq!(
            json(&run("ab|ac", "a(b|c)", Mode::Subset)),
            r#"{"mode":"subset","holds":true,"counterexample":null,"addition":{"status":"none"}}"#
        );
        assert_eq!(
            json(&run("ab|ac", "ab", Mode::Subset)),
            r#"{"mode":"subset","holds":false,"counterexample":"ac","addition":null}"#
        );
    }

    #[test]
    fn a_failed_addition_search_keeps_the_subset() {
        let outcome = session("abc", "abc|[a-z]{1000}")
            .compare(&CompareRequest {
                mode: Mode::Subset,
                state_limit: Some(100),
            })
            .unwrap();
        assert_eq!(
            outcome,
            Outcome::Subset {
                holds: true,
                counterexample: None,
                addition: Some(Addition::Unknown {
                    reason: "comparison exceeded the limit of 100 state pairs".to_owned()
                }),
            }
        );
    }

    #[test]
    fn disjoint_reports_a_shared_string() {
        assert_eq!(
            json(&run("a|b", "b|c", Mode::Disjoint)),
            r#"{"mode":"disjoint","holds":false,"counterexample":"b"}"#
        );
    }

    #[test]
    fn limits_produce_error_outcomes() {
        let outcome = session("[a-z]{20}", "[a-z]{20}")
            .compare(&CompareRequest {
                mode: Mode::Compare,
                state_limit: Some(3),
            })
            .unwrap();
        assert_eq!(
            outcome,
            Outcome::Error {
                message: "comparison exceeded the limit of 3 state pairs".to_owned()
            }
        );
    }

    #[test]
    fn compile_errors_are_reported_per_pattern() {
        let session = session(r"(?=a)", "a");
        let patterns = session.patterns(Some("a"));
        assert!(patterns.left.error.unwrap().contains("look-around"));
        assert_eq!(patterns.right.error, None);
        assert_eq!(patterns.right.test_match, Some(true));
        assert!(
            session
                .compare(&CompareRequest {
                    mode: Mode::Compare,
                    state_limit: None
                })
                .is_none()
        );
    }

    #[test]
    fn test_strings_use_whole_string_matching() {
        let patterns = session("ab", "a.*").patterns(Some("abc"));
        assert_eq!(patterns.left.test_match, Some(false));
        assert_eq!(patterns.right.test_match, Some(true));
        assert_eq!(session("a", "b").patterns(None).left.test_match, None);
    }

    #[test]
    fn large_patterns_fall_back_to_lazy_dfas() {
        let patterns = session("(a|b)*a(a|b){20}", "c").patterns(None);
        assert!(patterns.left.lazy);
        assert!(!patterns.right.lazy);
    }
}
