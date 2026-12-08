use std::collections::{BTreeSet, HashSet};

use replicant_regex::{
    CompareError, CompareOptions, Comparison, CompileOptions, Containment, Pattern, Relation, Side,
};

struct FinitePattern {
    source: String,
    language: BTreeSet<String>,
    compiled: Pattern,
    /// The same expression, forced onto the lazy DFA fallback.
    lazy: Pattern,
}

impl FinitePattern {
    fn new(source: String, language: BTreeSet<String>) -> Self {
        let compiled = Pattern::new(&source).unwrap();
        let lazy_options = CompileOptions {
            determinize_size_limit: Some(0),
            lazy_fallback: true,
            ..CompileOptions::default()
        };
        let lazy = Pattern::with_options(&source, &lazy_options).unwrap();
        Self {
            source,
            language,
            compiled,
            lazy,
        }
    }
}

/// An independent statement of the documented tie-breaking order.
fn byte_rank(byte: u8) -> (u8, u8) {
    let class = if byte.is_ascii_lowercase() {
        0
    } else if byte.is_ascii_uppercase() {
        1
    } else if byte.is_ascii_digit() {
        2
    } else if byte == b' ' {
        3
    } else if byte.is_ascii_graphic() {
        4
    } else if !byte.is_ascii() {
        5
    } else if matches!(byte, b'\t' | b'\n' | b'\r') {
        6
    } else {
        7
    };
    (class, byte)
}

fn witness_key(input: &str) -> (usize, Vec<(u8, u8)>) {
    (input.len(), input.bytes().map(byte_rank).collect())
}

/// Builds patterns with finite languages constructed directly, without parsing
/// or matching regexes. These expressions cannot accept strings outside their
/// finite sets, so the oracles check exact results over all inputs.
fn finite_patterns() -> Vec<FinitePattern> {
    let atoms = [
        ("", vec![""]),
        ("a", vec!["a"]),
        ("b", vec!["b"]),
        ("é", vec!["é"]),
        (r"\x00", vec!["\0"]),
        ("[a&&b]", vec![]),
    ];
    let mut patterns: Vec<_> = atoms
        .into_iter()
        .map(|(source, language)| {
            FinitePattern::new(
                source.to_owned(),
                language.into_iter().map(str::to_owned).collect(),
            )
        })
        .collect();
    let atom_count = patterns.len();
    for left in 0..atom_count {
        for right in 0..atom_count {
            let left = &patterns[left];
            let right = &patterns[right];
            let union = FinitePattern::new(
                format!("(?:{}|{})", left.source, right.source),
                left.language.union(&right.language).cloned().collect(),
            );
            let concatenation = FinitePattern::new(
                format!("(?:{})(?:{})", left.source, right.source),
                left.language
                    .iter()
                    .flat_map(|a| right.language.iter().map(move |b| format!("{a}{b}")))
                    .collect(),
            );
            patterns.extend([union, concatenation]);
        }
        let atom = &patterns[left];
        let mut optional_language = atom.language.clone();
        optional_language.insert(String::new());
        let optional = FinitePattern::new(format!("(?:{})?", atom.source), optional_language);
        let mut repeated_language = atom.language.clone();
        repeated_language.insert(String::new());
        repeated_language.extend(
            atom.language
                .iter()
                .flat_map(|a| atom.language.iter().map(move |b| format!("{a}{b}"))),
        );
        let repeated = FinitePattern::new(format!("(?:{}){{0,2}}", atom.source), repeated_language);
        patterns.extend([optional, repeated]);
    }
    patterns
}

/// The preferred example in a set: shortest, then most readable.
fn preferred<'a>(strings: impl Iterator<Item = &'a String>) -> Option<String> {
    strings.min_by_key(|input| witness_key(input)).cloned()
}

#[test]
fn generated_finite_languages_agree_with_set_operations() {
    let patterns = finite_patterns();
    for (index, left) in patterns.iter().enumerate() {
        for right in &patterns[index..] {
            let preferred = preferred(left.language.symmetric_difference(&right.language));
            let result = left.compiled.compare(&right.compiled).unwrap();
            for (l, r) in [
                (&left.lazy, &right.compiled),
                (&left.compiled, &right.lazy),
                (&left.lazy, &right.lazy),
            ] {
                assert_eq!(
                    l.compare(r).unwrap(),
                    result,
                    "lazy: {} vs {}",
                    left.source,
                    right.source
                );
            }
            match result {
                Comparison::Equivalent => {
                    assert_eq!(
                        left.language, right.language,
                        "{} vs {}",
                        left.source, right.source
                    );
                }
                Comparison::Different(example) => {
                    assert_eq!(
                        Some(&example.input),
                        preferred.as_ref(),
                        "{} vs {}: {example:?}",
                        left.source,
                        right.source,
                    );
                    let left_matches = left.language.contains(&example.input);
                    let right_matches = right.language.contains(&example.input);
                    assert_ne!(left_matches, right_matches, "{example:?}");
                    assert_eq!(left_matches, example.matched_by == Side::Left);
                }
            }
        }
    }
}

#[test]
fn generated_finite_languages_agree_on_relations() {
    let patterns = finite_patterns();
    let mut containments = HashSet::new();
    for left in &patterns {
        for right in &patterns {
            let expected = Relation {
                left_minus_right: preferred(left.language.difference(&right.language)),
                right_minus_left: preferred(right.language.difference(&left.language)),
                intersection: preferred(left.language.intersection(&right.language)),
            };
            let context = format!("{} vs {}", left.source, right.source);
            for (l, r) in [
                (&left.compiled, &right.compiled),
                (&left.lazy, &right.compiled),
                (&left.compiled, &right.lazy),
                (&left.lazy, &right.lazy),
            ] {
                assert_eq!(l.relate(r).unwrap(), expected, "{context}");
            }
            for (l, r) in [(&left.compiled, &right.compiled), (&left.lazy, &right.lazy)] {
                assert_eq!(
                    l.shortest_difference(r).unwrap(),
                    expected.left_minus_right,
                    "{context}"
                );
                assert_eq!(
                    l.shortest_intersection(r).unwrap(),
                    expected.intersection,
                    "{context}"
                );
            }
            let (l, r) = (&left.compiled, &right.compiled);
            let is_subset = left.language.is_subset(&right.language);
            let is_superset = left.language.is_superset(&right.language);
            let is_disjoint = left.language.is_disjoint(&right.language);
            assert_eq!(l.is_subset(r).unwrap(), is_subset, "{context}");
            assert_eq!(l.is_superset(r).unwrap(), is_superset, "{context}");
            assert_eq!(l.is_disjoint(r).unwrap(), is_disjoint, "{context}");
            // Swapping the patterns mirrors every result.
            let (l, r) = (&left.compiled, &right.compiled);
            assert_eq!(
                r.relate(l).unwrap(),
                Relation {
                    left_minus_right: expected.right_minus_left.clone(),
                    right_minus_left: expected.left_minus_right.clone(),
                    intersection: expected.intersection.clone(),
                },
                "{context}"
            );
            assert_eq!(
                r.shortest_intersection(l).unwrap(),
                expected.intersection,
                "{context}"
            );
            let containment = expected.containment();
            assert_eq!(
                containment,
                match (
                    left.language.is_subset(&right.language),
                    right.language.is_subset(&left.language),
                ) {
                    (true, true) => Containment::Equal,
                    (true, false) => Containment::Subset,
                    (false, true) => Containment::Superset,
                    (false, false) => Containment::Incomparable,
                }
            );
            assert_eq!(
                expected.is_disjoint(),
                left.language.is_disjoint(&right.language)
            );
            containments.insert((containment, expected.is_disjoint()));
        }
    }
    // All eight combinations occur. Equal languages are disjoint only when both
    // are empty, as for `[a&&b]` against itself.
    assert_eq!(containments.len(), 8, "{containments:?}");
}

#[test]
fn witnesses_cover_utf8_encoding_boundaries() {
    let empty = Pattern::new("[a&&b]").unwrap();
    // Include both sides of UTF-8 length changes, the surrogate gap, and the
    // largest scalar value. Every character is the unique witness for its pair.
    for character in [
        '\0',
        '\u{7F}',
        '\u{80}',
        '\u{7FF}',
        '\u{800}',
        '\u{D7FF}',
        '\u{E000}',
        '\u{FFFF}',
        '\u{10000}',
        '\u{10FFFF}',
    ] {
        let input = character.to_string();
        let pattern = Pattern::new(&format!(r"\x{{{:X}}}", u32::from(character))).unwrap();
        for (left, right, matched_by) in [
            (&pattern, &empty, Side::Left),
            (&empty, &pattern, Side::Right),
        ] {
            let Comparison::Different(example) = left.compare(right).unwrap() else {
                panic!("expected a witness for {character:?}");
            };
            assert_eq!(example.input, input);
            assert_eq!(example.matched_by, matched_by);
        }
    }
}

#[test]
fn assertions_preserve_whole_string_semantics() {
    for (left, right) in [
        (r"\Aa\z", "a"),
        (r"a\Ab", "[a&&b]"),
        (r"a\zb", "[a&&b]"),
        (r"(?-u:\B)é(?-u:\B)", "é"),
        (r"(?-u:\B)a", "[a&&b]"),
        (r"(?m:^a$\n^b$)", "a\nb"),
        (r"(?mR:^a$\r\n^b$)", "a\r\nb"),
    ] {
        let left_pattern = Pattern::new(left).unwrap();
        let right_pattern = Pattern::new(right).unwrap();
        assert_eq!(
            left_pattern.compare(&right_pattern).unwrap(),
            Comparison::Equivalent,
            "{left:?} vs {right:?}"
        );
    }
}

#[test]
fn comparisons_can_be_retried_after_exhausting_the_limit() {
    let left = Pattern::new("abc").unwrap();
    let right = Pattern::new("abd").unwrap();
    let options = CompareOptions {
        state_pair_limit: Some(1),
    };
    assert!(matches!(
        left.compare_with_options(&right, &options),
        Err(CompareError::StateLimitExceeded { limit: 1 }),
    ));
    let Comparison::Different(example) = left.compare(&right).unwrap() else {
        panic!("expected a counterexample after retrying");
    };
    match example.matched_by {
        Side::Left => assert_eq!(example.input, "abc"),
        Side::Right => assert_eq!(example.input, "abd"),
    }
}

#[test]
fn algebraic_identities_hold_for_infinite_languages() {
    for source in ["a", "ab|a", "a*", "[ab]", "é|猫", "(?:a?b)*"] {
        for (left, right) in [
            (
                format!("(?:{source})*"),
                format!("(?:{source})*(?:{source})*"),
            ),
            (
                format!("(?:{source})+"),
                format!("(?:{source})(?:{source})*"),
            ),
            (format!("(?:{source})?"), format!("(?:|{source})")),
        ] {
            let left_pattern = Pattern::new(&left).unwrap();
            let right_pattern = Pattern::new(&right).unwrap();
            assert_eq!(
                left_pattern.compare(&right_pattern).unwrap(),
                Comparison::Equivalent,
                "{left:?} vs {right:?}"
            );
        }
    }
}
