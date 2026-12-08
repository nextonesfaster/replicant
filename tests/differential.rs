//! Differential tests against the `regex` crate.
//!
//! Patterns are generated over the alphabet {a, b}, so every string they match
//! is made of `a` and `b`. Enumerating all such strings up to `MAX_LEN` gives an
//! exact oracle for every result up to that length. `regex` decides membership
//! with its own matching engines, independently of the DFAs this crate builds.
//! Both crates share the `regex-syntax` parser, so parsing is not under test.

use std::sync::OnceLock;

use proptest::{prelude::*, test_runner::TestCaseError};
use replicant_regex::{CompareOptions, Comparison, CompileOptions, Counterexample, Pattern, Side};

/// Every string over {a, b} up to this length is checked.
const MAX_LEN: usize = 8;

/// All strings over {a, b} of length at most `MAX_LEN`, shortest first and
/// then in readability order (`a` before `b`), which is the order in which
/// counterexamples are preferred.
fn words() -> &'static [String] {
    static WORDS: OnceLock<Vec<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut words = vec![String::new()];
        let mut start = 0;
        for _ in 0..MAX_LEN {
            let end = words.len();
            for index in start..end {
                for letter in ['a', 'b'] {
                    let word = format!("{}{letter}", words[index]);
                    words.push(word);
                }
            }
            start = end;
        }
        words
    })
}

/// A regular expression over {a, b}.
#[derive(Clone, Debug)]
enum Expr {
    /// Matches only the empty string.
    Empty,
    /// Matches nothing.
    Never,
    A,
    B,
    AnyLetter,
    Start,
    End,
    WordBoundary,
    NotWordBoundary,
    Concat(Box<Expr>, Box<Expr>),
    Alt(Box<Expr>, Box<Expr>),
    Star(Box<Expr>),
    Plus(Box<Expr>),
    Optional(Box<Expr>),
    Repeat(Box<Expr>, u32, u32),
}

impl Expr {
    fn render(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Never => "[a&&b]".to_owned(),
            Self::A => "a".to_owned(),
            Self::B => "b".to_owned(),
            Self::AnyLetter => "[ab]".to_owned(),
            Self::Start => "^".to_owned(),
            Self::End => "$".to_owned(),
            Self::WordBoundary => r"(?-u:\b)".to_owned(),
            Self::NotWordBoundary => r"(?-u:\B)".to_owned(),
            Self::Concat(left, right) => format!("{}{}", left.render(), right.render()),
            Self::Alt(left, right) => format!("(?:{}|{})", left.render(), right.render()),
            Self::Star(inner) => format!("(?:{})*", inner.render()),
            Self::Plus(inner) => format!("(?:{})+", inner.render()),
            Self::Optional(inner) => format!("(?:{})?", inner.render()),
            Self::Repeat(inner, min, max) => format!("(?:{}){{{min},{max}}}", inner.render()),
        }
    }
}

fn expr() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![
        1 => Just(Expr::Empty),
        1 => Just(Expr::Never),
        4 => Just(Expr::A),
        4 => Just(Expr::B),
        2 => Just(Expr::AnyLetter),
        1 => Just(Expr::Start),
        1 => Just(Expr::End),
        1 => Just(Expr::WordBoundary),
        1 => Just(Expr::NotWordBoundary),
    ];
    leaf.prop_recursive(5, 32, 2, |inner| {
        prop_oneof![
            4 => (inner.clone(), inner.clone())
                .prop_map(|(left, right)| Expr::Concat(Box::new(left), Box::new(right))),
            2 => (inner.clone(), inner.clone())
                .prop_map(|(left, right)| Expr::Alt(Box::new(left), Box::new(right))),
            1 => inner.clone().prop_map(|inner| Expr::Star(Box::new(inner))),
            1 => inner.clone().prop_map(|inner| Expr::Plus(Box::new(inner))),
            1 => inner.clone().prop_map(|inner| Expr::Optional(Box::new(inner))),
            2 => (inner, 0..=3u32, 0..=2u32)
                .prop_map(|(inner, min, extra)| Expr::Repeat(Box::new(inner), min, min + extra)),
        ]
    })
}

/// Pairs of expressions. Independent pairs are almost always incomparable, so
/// pairs built to be equal or nested are mixed in.
fn pair() -> impl Strategy<Value = (Expr, Expr)> {
    let independent = (expr(), expr());
    // `left | other` contains `left`.
    let nested = (expr(), expr()).prop_map(|(left, other)| {
        let right = Expr::Alt(Box::new(left.clone()), Box::new(other));
        (left, right)
    });
    // Rewrites that preserve the language.
    let equal = (expr(), 0..4u8).prop_map(|(left, rewrite)| {
        let boxed = || Box::new(left.clone());
        let right = match rewrite {
            0 => Expr::Alt(boxed(), boxed()),
            1 => Expr::Concat(Box::new(Expr::Empty), boxed()),
            2 => Expr::Repeat(boxed(), 1, 1),
            _ => Expr::Alt(boxed(), Box::new(Expr::Never)),
        };
        (left, right)
    });
    (
        prop_oneof![2 => independent, 1 => nested, 1 => equal],
        any::<bool>(),
    )
        .prop_map(|((left, right), swap)| if swap { (right, left) } else { (left, right) })
}

/// A pattern compiled by both crates and with both engines.
struct Compiled {
    source: String,
    oracle: regex::Regex,
    eager: Pattern,
    lazy: Pattern,
}

impl Compiled {
    fn new(expr: &Expr) -> Result<Self, TestCaseError> {
        let source = expr.render();
        let oracle = regex::Regex::new(&format!("^(?:{source})$"))
            .map_err(|error| TestCaseError::fail(format!("regex rejected {source:?}: {error}")))?;
        let eager = Pattern::new(&source)
            .map_err(|error| TestCaseError::fail(format!("rejected {source:?}: {error}")))?;
        let lazy_options = CompileOptions {
            determinize_size_limit: Some(0),
            lazy_fallback: true,
            ..CompileOptions::default()
        };
        let lazy = Pattern::with_options(&source, &lazy_options)
            .map_err(|error| TestCaseError::fail(format!("lazy rejected {source:?}: {error}")))?;
        prop_assert!(!eager.is_lazy() && lazy.is_lazy());
        Ok(Self {
            source,
            oracle,
            eager,
            lazy,
        })
    }

    fn matches(&self, input: &str) -> bool {
        self.oracle.is_match(input)
    }
}

/// Checks a reported example of a region against the enumerated oracle.
///
/// If the region has a string of length at most `MAX_LEN`, the example must
/// be the first one. Otherwise it must be absent or a longer string in the
/// region.
fn check_region(
    name: &str,
    actual: Option<&str>,
    first: Option<&str>,
    in_region: impl Fn(&str) -> bool,
) -> Result<(), TestCaseError> {
    match first {
        Some(first) => prop_assert_eq!(actual, Some(first), "{}", name),
        None => {
            if let Some(input) = actual {
                prop_assert!(
                    input.len() > MAX_LEN,
                    "{name}: {input:?} was not enumerated"
                );
                prop_assert!(input.bytes().all(|byte| matches!(byte, b'a' | b'b')));
                prop_assert!(in_region(input), "{name}: {input:?} is not in the region");
            }
        }
    }
    Ok(())
}

fn check(left: &Compiled, right: &Compiled) -> Result<(), TestCaseError> {
    let words = words();
    let left_matches: Vec<bool> = words.iter().map(|word| left.matches(word)).collect();
    let right_matches: Vec<bool> = words.iter().map(|word| right.matches(word)).collect();

    // Matching agrees with `regex` on every enumerated string.
    for (compiled, expected) in [(left, &left_matches), (right, &right_matches)] {
        for (word, &matches) in words.iter().zip(expected) {
            prop_assert_eq!(
                compiled.eager.is_match(word),
                matches,
                "{:?} on {:?}",
                compiled.source,
                word
            );
            prop_assert_eq!(
                compiled.lazy.is_match(word),
                matches,
                "lazy {:?} on {:?}",
                compiled.source,
                word
            );
        }
    }

    let first = |wanted: (bool, bool)| {
        (0..words.len())
            .find(|&index| (left_matches[index], right_matches[index]) == wanted)
            .map(|index| words[index].as_str())
    };
    let left_minus_right = first((true, false));
    let right_minus_left = first((false, true));
    let intersection = first((true, true));
    let in_left_minus_right = |input: &str| left.matches(input) && !right.matches(input);
    let in_right_minus_left = |input: &str| !left.matches(input) && right.matches(input);
    let in_intersection = |input: &str| left.matches(input) && right.matches(input);

    let options = CompareOptions::default();
    for (l, r) in [
        (&left.eager, &right.eager),
        (&left.lazy, &right.lazy),
        (&left.eager, &right.lazy),
    ] {
        let relation = l
            .relate_with_options(r, &options)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        check_region(
            "left minus right",
            relation.left_minus_right.as_deref(),
            left_minus_right,
            in_left_minus_right,
        )?;
        check_region(
            "right minus left",
            relation.right_minus_left.as_deref(),
            right_minus_left,
            in_right_minus_left,
        )?;
        check_region(
            "intersection",
            relation.intersection.as_deref(),
            intersection,
            in_intersection,
        )?;

        // The single-region methods agree with `relate`.
        let error = |error: replicant_regex::CompareError| TestCaseError::fail(error.to_string());
        prop_assert_eq!(
            l.shortest_difference(r).map_err(error)?,
            relation.left_minus_right.clone()
        );
        prop_assert_eq!(
            r.shortest_difference(l).map_err(error)?,
            relation.right_minus_left.clone()
        );
        prop_assert_eq!(
            l.shortest_intersection(r).map_err(error)?,
            relation.intersection.clone()
        );
        prop_assert_eq!(
            l.is_subset(r).map_err(error)?,
            relation.left_minus_right.is_none()
        );
        prop_assert_eq!(
            l.is_superset(r).map_err(error)?,
            relation.right_minus_left.is_none()
        );
        prop_assert_eq!(
            l.is_disjoint(r).map_err(error)?,
            relation.intersection.is_none()
        );

        // `compare` reports the first of the two differences.
        let difference = match (&relation.left_minus_right, &relation.right_minus_left) {
            (None, None) => None,
            (Some(input), None) => Some((input, Side::Left)),
            (None, Some(input)) => Some((input, Side::Right)),
            (Some(left_input), Some(right_input)) => {
                // Over {a, b}, readability order is ordinary string order.
                if (left_input.len(), left_input) < (right_input.len(), right_input) {
                    Some((left_input, Side::Left))
                } else {
                    Some((right_input, Side::Right))
                }
            }
        };
        let expected = match difference {
            None => Comparison::Equivalent,
            Some((input, matched_by)) => Comparison::Different(Counterexample {
                input: input.clone(),
                matched_by,
            }),
        };
        prop_assert_eq!(l.compare(r).map_err(error)?, expected.clone());
        prop_assert_eq!(
            l.is_equivalent(r).map_err(error)?,
            expected == Comparison::Equivalent
        );
    }
    Ok(())
}

proptest! {
    // `PROPTEST_CASES` overrides the default for longer local runs.
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|cases| cases.parse().ok())
            .unwrap_or(512),
        ..ProptestConfig::default()
    })]

    #[test]
    fn results_agree_with_the_regex_crate((left, right) in pair()) {
        let left = Compiled::new(&left)?;
        let right = Compiled::new(&right)?;
        check(&left, &right)?;
    }
}

#[test]
fn enumeration_is_ordered_and_complete() {
    let words = words();
    assert_eq!(words.len(), (1 << (MAX_LEN + 1)) - 1);
    assert!(
        words
            .windows(2)
            .all(|pair| (pair[0].len(), &pair[0]) < (pair[1].len(), &pair[1]))
    );
}
