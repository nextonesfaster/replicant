use std::{collections::HashSet, error::Error, fmt, hash::Hash};

use regex_automata::{
    Anchored,
    dfa::{Automaton, dense},
    hybrid::{self, LazyStateID},
    util::{primitives::StateID, start},
};

/// The result of comparing the languages of two patterns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// Both patterns match exactly the same strings.
    Equivalent,
    /// The patterns differ on the given counterexample.
    Different(Counterexample),
}

/// A shortest string matched by exactly one of the compared patterns.
///
/// Length is measured in UTF-8 bytes. When several strings have the same minimum
/// length, the first one under a readability order is returned: strings are
/// compared byte by byte, preferring lowercase ASCII letters, then uppercase
/// letters, digits, space, other printable ASCII, non-ASCII bytes, ASCII
/// whitespace controls (`\t`, `\n`, `\r`), and finally other control bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterexample {
    /// The input that distinguishes the patterns. May be empty.
    pub input: String,
    /// The pattern that matches the input.
    pub matched_by: Side,
}

/// How the languages of two patterns relate, with a shortest example of each
/// region of their Venn diagram.
///
/// Each field is `None` exactly when its region is empty. Examples are chosen
/// as described for [`Counterexample`]: shortest in UTF-8 bytes, ties broken
/// toward readable strings.
///
/// Returned by [`Pattern::relate`](crate::Pattern::relate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    /// A shortest string matched by the left pattern but not the right.
    pub left_minus_right: Option<String>,
    /// A shortest string matched by the right pattern but not the left.
    pub right_minus_left: Option<String>,
    /// A shortest string matched by both patterns.
    pub intersection: Option<String>,
}

impl Relation {
    /// Returns how the two languages are related by inclusion.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{Containment, Pattern};
    ///
    /// let left = Pattern::new("ab")?;
    /// let right = Pattern::new("ab|ac")?;
    /// assert_eq!(left.relate(&right)?.containment(), Containment::Subset);
    /// assert_eq!(right.relate(&left)?.containment(), Containment::Superset);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn containment(&self) -> Containment {
        match (&self.left_minus_right, &self.right_minus_left) {
            (None, None) => Containment::Equal,
            (None, Some(_)) => Containment::Subset,
            (Some(_), None) => Containment::Superset,
            (Some(_), Some(_)) => Containment::Incomparable,
        }
    }

    /// Returns `true` if no string is matched by both patterns.
    ///
    /// This is independent of [`containment`](Self::containment). A pattern
    /// that matches nothing is disjoint from every pattern and also a subset
    /// of it.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{Containment, Pattern};
    ///
    /// let relation = Pattern::new("a+")?.relate(&Pattern::new("b+")?)?;
    /// assert!(relation.is_disjoint());
    /// assert_eq!(relation.containment(), Containment::Incomparable);
    ///
    /// // `[a&&b]` matches nothing.
    /// let relation = Pattern::new("[a&&b]")?.relate(&Pattern::new("a")?)?;
    /// assert!(relation.is_disjoint());
    /// assert_eq!(relation.containment(), Containment::Subset);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn is_disjoint(&self) -> bool {
        self.intersection.is_none()
    }
}

/// How two languages are related by inclusion.
///
/// Exactly one variant holds for any pair of patterns. Whether the patterns
/// share any string is a separate question, answered by
/// [`Relation::is_disjoint`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Containment {
    /// Both patterns match exactly the same strings.
    Equal,
    /// Every string matched by the left pattern is matched by the right, which
    /// matches at least one more.
    Subset,
    /// Every string matched by the right pattern is matched by the left, which
    /// matches at least one more.
    Superset,
    /// Each pattern matches a string that the other does not.
    Incomparable,
}

/// A pattern's position in a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The pattern on which the comparison method was called.
    Left,
    /// The pattern passed as the `other` argument.
    Right,
}

/// Configuration for comparing two patterns.
///
/// Options are set with chained methods, each of which takes and returns the
/// configuration. `get_*` methods read them back.
///
/// # Examples
///
/// ```
/// use replicant_regex::{CompareOptions, Pattern};
///
/// let options = CompareOptions::new().state_pair_limit(Some(500_000));
/// let left = Pattern::new("ab|ac")?;
/// let right = Pattern::new("a(b|c)")?;
/// assert!(left.is_equivalent_with_options(&right, &options)?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareOptions {
    state_pair_limit: Option<usize>,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            state_pair_limit: Some(100_000),
        }
    }
}

impl CompareOptions {
    /// Returns the default configuration. Same as [`Default::default`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the maximum number of distinct DFA state pairs stored during
    /// comparison.
    ///
    /// Defaults to 100,000 pairs. The initial pair counts toward the limit.
    /// `None` disables the limit.
    #[must_use]
    pub fn state_pair_limit(mut self, pairs: Option<usize>) -> Self {
        self.state_pair_limit = pairs;
        self
    }

    /// Returns the state pair limit.
    #[must_use]
    pub fn get_state_pair_limit(&self) -> Option<usize> {
        self.state_pair_limit
    }
}

/// An error returned when a pattern comparison cannot be completed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CompareError {
    /// The comparison required more state pairs than the configured limit.
    StateLimitExceeded {
        /// The configured state pair limit.
        limit: usize,
    },
    /// A pattern compiled to a lazy DFA needed more states than its cache
    /// could hold.
    ///
    /// A pattern uses a lazy DFA with [`DfaKind::Lazy`](crate::DfaKind::Lazy),
    /// or with [`DfaKind::Auto`](crate::DfaKind::Auto) when its full DFA
    /// exceeds a compilation size limit. Increasing
    /// [`CompileOptions::dfa_size_limit`](crate::CompileOptions::dfa_size_limit)
    /// raises the cache limit.
    CacheLimitExceeded {
        /// The pattern whose cache was exhausted.
        side: Side,
        /// The configured cache limit in bytes, or `None` if it was disabled
        /// and the lazy DFA ran out of representable states instead.
        limit: Option<usize>,
    },
}

impl fmt::Display for CompareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StateLimitExceeded { limit } => {
                write!(f, "comparison exceeded the limit of {limit} state pairs")
            }
            Self::CacheLimitExceeded { side, limit } => {
                let side = match side {
                    Side::Left => "left",
                    Side::Right => "right",
                };
                match limit {
                    Some(limit) => write!(
                        f,
                        "comparison exceeded the lazy DFA cache limit of {limit} bytes \
                         for the {side} pattern"
                    ),
                    None => write!(
                        f,
                        "comparison exceeded the maximum number of lazy DFA states \
                         for the {side} pattern"
                    ),
                }
            }
        }
    }
}

impl Error for CompareError {}

/// A lazy DFA's cache filled up. Clearing it would invalidate stored states.
pub(crate) struct Exhausted;

/// A deterministic automaton that the comparison can step through.
pub(crate) trait Walk {
    type State: Copy + Eq + Hash;

    fn start(&mut self) -> Result<Self::State, Exhausted>;
    fn next(&mut self, state: Self::State, byte: u8) -> Result<Self::State, Exhausted>;
    /// Whether an input ending in `state` is accepted.
    fn accepts(&mut self, state: Self::State) -> Result<bool, Exhausted>;
    /// Whether no input reaching `state` can be extended to an accepted one.
    ///
    /// May return `false` for some such states; it is only used to prune.
    fn is_dead(&self, state: Self::State) -> bool;
}

/// A fully built DFA. Its transitions never fail.
pub(crate) struct EagerWalk<'a> {
    pub(crate) dfa: &'a dense::DFA<Vec<u32>>,
    pub(crate) start: StateID,
}

impl Walk for EagerWalk<'_> {
    type State = StateID;

    fn start(&mut self) -> Result<StateID, Exhausted> {
        Ok(self.start)
    }

    fn next(&mut self, state: StateID, byte: u8) -> Result<StateID, Exhausted> {
        Ok(self.dfa.next_state(state, byte))
    }

    fn accepts(&mut self, state: StateID) -> Result<bool, Exhausted> {
        // regex-automata delays acceptance by one transition. End of input is
        // a distinct symbol, not a byte, and must be checked even for "".
        Ok(self.dfa.is_match_state(self.dfa.next_eoi_state(state)))
    }

    fn is_dead(&self, state: StateID) -> bool {
        self.dfa.is_dead_state(state)
    }
}

/// A lazy DFA that builds states on demand in its own cache.
///
/// The DFA must be configured to give up instead of clearing its cache:
/// clearing would invalidate the state IDs stored by the search.
pub(crate) struct LazyWalk<'a> {
    dfa: &'a hybrid::dfa::DFA,
    cache: hybrid::dfa::Cache,
}

impl<'a> LazyWalk<'a> {
    pub(crate) fn new(dfa: &'a hybrid::dfa::DFA) -> Self {
        Self {
            dfa,
            cache: dfa.create_cache(),
        }
    }
}

impl Walk for LazyWalk<'_> {
    type State = LazyStateID;

    fn start(&mut self) -> Result<LazyStateID, Exhausted> {
        let config = start::Config::new().anchored(Anchored::Yes);
        // The DFA has no quit bytes and no look-behind byte is given, so the
        // only possible failure is a full cache.
        self.dfa
            .start_state(&mut self.cache, &config)
            .map_err(|_| Exhausted)
    }

    fn next(&mut self, state: LazyStateID, byte: u8) -> Result<LazyStateID, Exhausted> {
        self.dfa
            .next_state(&mut self.cache, state, byte)
            .map_err(|_| Exhausted)
    }

    fn accepts(&mut self, state: LazyStateID) -> Result<bool, Exhausted> {
        let eoi = self
            .dfa
            .next_eoi_state(&mut self.cache, state)
            .map_err(|_| Exhausted)?;
        Ok(eoi.is_match())
    }

    fn is_dead(&self, state: LazyStateID) -> bool {
        state.is_dead()
    }
}

/// The regions of two languages' Venn diagram.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Regions {
    pub(crate) left_minus_right: bool,
    pub(crate) right_minus_left: bool,
    pub(crate) intersection: bool,
}

impl Regions {
    pub(crate) const DIFFERENCES: Self = Self {
        left_minus_right: true,
        right_minus_left: true,
        intersection: false,
    };
    pub(crate) const ALL: Self = Self {
        left_minus_right: true,
        right_minus_left: true,
        intersection: true,
    };

    fn any(self) -> bool {
        self.left_minus_right || self.right_minus_left || self.intersection
    }

    /// Whether a pair whose states are alive as given can still reach a
    /// string in one of these regions.
    fn reachable(self, left_alive: bool, right_alive: bool) -> bool {
        (self.left_minus_right && left_alive)
            || (self.right_minus_left && right_alive)
            || (self.intersection && left_alive && right_alive)
    }
}

/// What a search should find.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Goal {
    /// Regions to find a shortest example of.
    pub(crate) regions: Regions,
    /// Stop at the first example instead of searching for every region.
    pub(crate) first_only: bool,
}

/// Shortest examples found by a search.
///
/// A wanted region that is `None` is empty, unless the search stopped early
/// because [`Goal::first_only`] was set.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub(crate) left_minus_right: Option<String>,
    pub(crate) right_minus_left: Option<String>,
    pub(crate) intersection: Option<String>,
}

/// Explores pairs of states in breadth-first order.
///
/// `left_limit` and `right_limit` are the lazy cache limits reported if the
/// corresponding walk is exhausted.
pub(crate) fn search<L: Walk, R: Walk>(
    mut left_walk: L,
    left_limit: Option<usize>,
    mut right_walk: R,
    right_limit: Option<usize>,
    options: &CompareOptions,
    goal: Goal,
) -> Result<Found, CompareError> {
    if options.state_pair_limit == Some(0) {
        return Err(CompareError::StateLimitExceeded { limit: 0 });
    }
    let left_exhausted = |_| CompareError::CacheLimitExceeded {
        side: Side::Left,
        limit: left_limit,
    };
    let right_exhausted = |_| CompareError::CacheLimitExceeded {
        side: Side::Right,
        limit: right_limit,
    };

    let mut found = Found::default();
    // Regions still to be found.
    let mut missing = goal.regions;
    if !missing.any() {
        return Ok(found);
    }

    let start = (
        left_walk.start().map_err(left_exhausted)?,
        right_walk.start().map_err(right_exhausted)?,
    );
    let mut visited = HashSet::from([start]);
    let mut nodes = vec![SearchNode {
        states: start,
        predecessor: None,
    }];
    // Appending successors and visiting nodes in insertion order gives BFS.
    // Each region's first example is therefore its smallest.
    let mut index = 0;
    while index < nodes.len() {
        let (left, right) = nodes[index].states;
        let left_accepts = left_walk.accepts(left).map_err(left_exhausted)?;
        let right_accepts = right_walk.accepts(right).map_err(right_exhausted)?;
        let region = match (left_accepts, right_accepts) {
            (true, false) => Some((&mut missing.left_minus_right, &mut found.left_minus_right)),
            (false, true) => Some((&mut missing.right_minus_left, &mut found.right_minus_left)),
            (true, true) => Some((&mut missing.intersection, &mut found.intersection)),
            (false, false) => None,
        };
        if let Some((wanted, example)) = region
            && *wanted
        {
            *wanted = false;
            *example = Some(reconstruct(&nodes, index));
            if goal.first_only || !missing.any() {
                return Ok(found);
            }
        }

        // Skip pairs that cannot lead to a missing region. A dead state stays
        // dead, so the pair's successors could not either.
        let left_alive = !left_walk.is_dead(left);
        let right_alive = !right_walk.is_dead(right);
        if !missing.reachable(left_alive, right_alive) {
            index += 1;
            continue;
        }

        // Patterns can only accept valid UTF-8, so invalid byte strings
        // cannot distinguish them. Byte transitions still cover every
        // possible UTF-8 string, including multibyte characters.
        //
        // Expanding successors in a fixed order makes BFS discover each pair
        // first through the smallest path under that order. The first pair in
        // a region therefore yields the smallest shortest example.
        for &byte in &BYTE_ORDER {
            let next = (
                left_walk.next(left, byte).map_err(left_exhausted)?,
                right_walk.next(right, byte).map_err(right_exhausted)?,
            );
            if visited.contains(&next) {
                continue;
            }
            if let Some(limit) = options.state_pair_limit
                && nodes.len() >= limit
            {
                return Err(CompareError::StateLimitExceeded { limit });
            }
            visited.insert(next);
            nodes.push(SearchNode {
                states: next,
                predecessor: Some((index, byte)),
            });
        }
        index += 1;
    }

    Ok(found)
}

/// Every byte, most readable first. Ties between equally short witnesses are
/// broken lexicographically by position in this order.
const BYTE_ORDER: [u8; 256] = byte_order();

const fn byte_order() -> [u8; 256] {
    const fn is_readable_control(byte: u8) -> bool {
        matches!(byte, b'\t' | b'\n' | b'\r')
    }
    const fn class(byte: u8) -> u8 {
        match byte {
            b'a'..=b'z' => 0,
            b'A'..=b'Z' => 1,
            b'0'..=b'9' => 2,
            b' ' => 3,
            b'!'..=b'~' => 4,
            0x80..=0xFF => 5,
            _ if is_readable_control(byte) => 6,
            _ => 7,
        }
    }

    let mut order = [0; 256];
    let mut next = 0;
    let mut wanted = 0;
    while wanted <= 7 {
        let mut byte = 0;
        while byte <= 255 {
            if class(byte as u8) == wanted {
                order[next] = byte as u8;
                next += 1;
            }
            byte += 1;
        }
        wanted += 1;
    }
    assert!(next == 256);
    order
}

struct SearchNode<L, R> {
    states: (L, R),
    predecessor: Option<(usize, u8)>,
}

fn reconstruct<L, R>(nodes: &[SearchNode<L, R>], mut index: usize) -> String {
    let mut bytes = Vec::new();
    while let Some((parent, byte)) = nodes[index].predecessor {
        bytes.push(byte);
        index = parent;
    }
    bytes.reverse();
    // The accepting pattern was compiled to match only valid UTF-8 strings.
    String::from_utf8(bytes).expect("a counterexample accepted by a pattern is valid UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pattern;

    fn compare(left: &str, right: &str, expected: bool) {
        let left = Pattern::new(left).unwrap();
        let right = Pattern::new(right).unwrap();
        assert_eq!(left.is_equivalent(&right).unwrap(), expected);
        assert_eq!(right.is_equivalent(&left).unwrap(), expected);
        for (left, right) in [(&left, &right), (&right, &left)] {
            match left.compare(right).unwrap() {
                Comparison::Equivalent => assert!(expected),
                Comparison::Different(example) => {
                    assert!(!expected);
                    assert_ne!(
                        left.is_match(&example.input),
                        right.is_match(&example.input)
                    );
                    assert_eq!(
                        left.is_match(&example.input),
                        example.matched_by == Side::Left
                    );
                }
            }
        }
    }

    #[test]
    fn equivalent_expressions() {
        for (left, right) in [
            ("ab|ac", "a(b|c)"),
            ("a", "^a$"),
            ("[a-c]", "a|b|c"),
            ("a*", "(?:aa*|)"),
            ("a*?", "a*"),
            ("a|ab", "ab?"),
            ("(a+)", "a+"),
            ("(?i:a)", "[aA]"),
            ("(?x)a # comment", "a"),
            ("(?m)^a$", "a"),
        ] {
            compare(left, right, true);
        }
    }

    #[test]
    fn different_expressions() {
        for (left, right) in [
            ("^(ab|ac)*$", "^a(b|c)*$"),
            ("a", "b"),
            ("a*", "a+"),
            ("ab", "abc"),
            ("a", "a|ab"),
            ("a{40}", "a{41}"),
            (".", "(?s:.)"),
            (r"a\x00", "a"),
            (r"[\x00-\xFE]", r"[\x00-\xFF]"),
        ] {
            compare(left, right, false);
        }
    }

    #[test]
    fn empty_strings_and_empty_languages() {
        compare("", "a{0}", true);
        compare("", "a", false);
        compare("", "a*", false);
        compare("[a&&b]", "[^\\s\\S]", true);
        compare("[a&&b]", "", false);
        compare("[a&&b]", "a", false);
    }

    #[test]
    fn equivalent_cycles_terminate() {
        compare("(a|b)*", "[ab]*", true);
        compare("(?s:.)*", "(?s:.)*", true);
    }

    #[test]
    fn compares_unicode_languages() {
        compare("é|猫", "[é猫]", true);
        compare("é", "e\u{301}", false);
        compare("🦉", "🦊", false);
        compare(r"\p{Greek}", r"[\p{Greek}]", true);
        compare(r"\w", r"(?-u:\w)", false);
        compare(".", r"[\x00-\x09\x0B-\x7F]", false);
    }

    #[test]
    fn compares_ascii_word_boundaries() {
        compare(r"(?-u:\b)cat(?-u:\b)", "cat", true);
        compare(r"(?-u:\b)é", "é", false);
    }

    #[test]
    fn zero_limit_cannot_store_the_initial_pair() {
        let pattern = Pattern::new("a").unwrap();
        let options = CompareOptions::new().state_pair_limit(Some(0));
        assert_eq!(
            pattern.is_equivalent_with_options(&pattern, &options),
            Err(CompareError::StateLimitExceeded { limit: 0 }),
        );
        assert_eq!(
            pattern.compare_with_options(&pattern, &options),
            Err(CompareError::StateLimitExceeded { limit: 0 }),
        );
    }

    #[test]
    fn exhaustion_does_not_report_equivalence_or_inequivalence() {
        let left = Pattern::new("a").unwrap();
        let options = CompareOptions::new().state_pair_limit(Some(1));
        for right in ["a", "b"] {
            let right = Pattern::new(right).unwrap();
            assert_eq!(
                left.is_equivalent_with_options(&right, &options),
                Err(CompareError::StateLimitExceeded { limit: 1 }),
            );
            assert_eq!(
                left.compare_with_options(&right, &options),
                Err(CompareError::StateLimitExceeded { limit: 1 }),
            );
        }
    }

    #[test]
    fn empty_string_difference_needs_only_the_initial_pair() {
        let left = Pattern::new("").unwrap();
        let right = Pattern::new("a").unwrap();
        let options = CompareOptions::new().state_pair_limit(Some(1));
        assert!(!left.is_equivalent_with_options(&right, &options).unwrap());
        assert_eq!(
            left.compare_with_options(&right, &options).unwrap(),
            Comparison::Different(Counterexample {
                input: String::new(),
                matched_by: Side::Left,
            }),
        );
    }

    #[test]
    fn limits_can_be_increased_or_disabled() {
        let left = Pattern::new("(ab|ac)*").unwrap();
        for limit in [Some(100), None] {
            let options = CompareOptions::new().state_pair_limit(limit);
            let same = Pattern::new("(a[bc])*").unwrap();
            let different = Pattern::new("a(b|c)*").unwrap();
            assert!(left.is_equivalent_with_options(&same, &options).unwrap());
            assert!(
                !left
                    .is_equivalent_with_options(&different, &options)
                    .unwrap()
            );
        }
    }

    #[test]
    fn reconstructs_shortest_witnesses_and_the_accepting_side() {
        for (left, right, input, matched_by) in [
            ("(ab|ac)*", "a(b|c)*", "", Side::Left),
            ("a", "a|ab", "ab", Side::Right),
            ("a*b", "a*c", "b", Side::Left),
            ("[^\\s\\S]", "🦉", "🦉", Side::Right),
            (".", "(?s:.)", "\n", Side::Right),
            (r"a\x00", "[^\\s\\S]", "a\0", Side::Left),
        ] {
            let left = Pattern::new(left).unwrap();
            let right = Pattern::new(right).unwrap();
            assert_eq!(
                left.compare(&right).unwrap(),
                Comparison::Different(Counterexample {
                    input: input.to_owned(),
                    matched_by,
                }),
            );
            assert_eq!(
                right.compare(&left).unwrap(),
                Comparison::Different(Counterexample {
                    input: input.to_owned(),
                    matched_by: match matched_by {
                        Side::Left => Side::Right,
                        Side::Right => Side::Left,
                    },
                }),
            );
        }
    }

    #[test]
    fn shortest_means_bytes_rather_than_characters() {
        let left = Pattern::new("猫|ab").unwrap();
        let right = Pattern::new("[a&&b]").unwrap();
        assert_eq!(
            left.compare(&right).unwrap(),
            Comparison::Different(Counterexample {
                input: "ab".to_owned(),
                matched_by: Side::Left,
            }),
        );
    }

    #[test]
    fn byte_order_is_a_permutation() {
        let mut seen = [false; 256];
        for byte in BYTE_ORDER {
            assert!(!seen[usize::from(byte)], "{byte:#04x} appears twice");
            seen[usize::from(byte)] = true;
        }
        assert_eq!(&BYTE_ORDER[..3], b"abc");
        assert_eq!(BYTE_ORDER[255], 0x7F);
    }

    #[test]
    fn ties_prefer_readable_witnesses() {
        for (left, right, input, matched_by) in [
            (".", "[a-z]", "A", Side::Left),
            (".", "[^a]", "a", Side::Left),
            ("foo", ".*foo.*", "afoo", Side::Right),
            (r"\d", "[0-8]", "9", Side::Left),
            ("(?s:.)", "[[:alnum:]]", " ", Side::Left),
            ("(?s:.)", "[ [:graph:]]", "\t", Side::Left),
            ("(?s:.)", "[\t\n\r [:graph:]]", "\0", Side::Left),
            (r"é|[\x00-\x08]{2}", "[a&&b]", "é", Side::Left),
            (r"[\x00-\x08]{2}|é", "[a&&b]", "é", Side::Left),
        ] {
            let left_pattern = Pattern::new(left).unwrap();
            let right_pattern = Pattern::new(right).unwrap();
            assert_eq!(
                left_pattern.compare(&right_pattern).unwrap(),
                Comparison::Different(Counterexample {
                    input: input.to_owned(),
                    matched_by,
                }),
                "{left:?} vs {right:?}",
            );
        }
    }

    fn lazy(pattern: &str) -> Pattern {
        // A zero determinization limit makes every pattern fall back.
        let options = crate::CompileOptions::new().dfa_kind(crate::DfaKind::Lazy);
        let pattern = Pattern::with_options(pattern, &options).unwrap();
        assert!(pattern.is_lazy());
        pattern
    }

    #[test]
    fn lazy_and_eager_dfas_give_identical_results() {
        for (left, right) in [
            ("ab|ac", "a(b|c)"),
            ("a*", "(?:aa*|)"),
            ("(?i:a)", "[aA]"),
            ("(?m)^a$", "a"),
            ("(a|b)*", "[ab]*"),
            ("(?s:.)*", "(?s:.)*"),
            ("é|猫", "[é猫]"),
            (r"\p{Greek}", r"[\p{Greek}]"),
            (r"(?-u:\b)cat(?-u:\b)", "cat"),
            ("[a&&b]", "[^\\s\\S]"),
            ("^(ab|ac)*$", "^a(b|c)*$"),
            ("a{40}", "a{41}"),
            (".", "(?s:.)"),
            (r"a\x00", "a"),
            (r"\w", r"(?-u:\w)"),
            ("é", "e\u{301}"),
            ("", "a"),
            ("foo", ".*foo.*"),
            (r"\w+@\w+\.\w{2,10}", r"\w+@\w+\.\w{2,11}"),
        ] {
            let eager = (Pattern::new(left).unwrap(), Pattern::new(right).unwrap());
            assert!(!eager.0.is_lazy() && !eager.1.is_lazy());
            let lazy = (lazy(left), lazy(right));
            let expected = eager.0.compare(&eager.1).unwrap();
            for (l, r) in [(&eager.0, &lazy.1), (&lazy.0, &eager.1), (&lazy.0, &lazy.1)] {
                assert_eq!(l.compare(r).unwrap(), expected, "{left:?} vs {right:?}");
            }
        }
    }

    #[test]
    fn lazy_dfas_find_shallow_witnesses_beyond_full_dfa_limits() {
        // Smaller limits keep the failed full DFA builds quick.
        let options = crate::CompileOptions::new()
            .dfa_size_limit(Some(1024 * 1024))
            .determinize_size_limit(Some(1024 * 1024))
            .dfa_kind(crate::DfaKind::Auto);
        let blowup = "(a|b)*a(a|b){20}";
        for (left, right, input, matched_by) in [
            (blowup, "c", "c", Side::Right),
            ("x", r"y\w{100}", "x", Side::Left),
            (
                &format!("[a-z]{{3}}|{blowup}") as &str,
                &format!("[a-z]{{4}}|{blowup}"),
                "aaa",
                Side::Left,
            ),
        ] {
            let left = Pattern::with_options(left, &options).unwrap();
            let right = Pattern::with_options(right, &options).unwrap();
            assert!(left.is_lazy() || right.is_lazy());
            assert_eq!(
                left.compare(&right).unwrap(),
                Comparison::Different(Counterexample {
                    input: input.to_owned(),
                    matched_by,
                }),
            );
        }
    }

    #[test]
    fn exhausting_a_lazy_cache_is_an_error() {
        // Proving this equivalence needs every one of the ~2^21 states.
        let options = crate::CompileOptions::new()
            .dfa_size_limit(Some(1024 * 1024))
            .dfa_kind(crate::DfaKind::Auto);
        let left = Pattern::with_options("(a|b)*a(a|b){20}", &options).unwrap();
        let right = Pattern::with_options("(?:a|b)*a[ab]{20}", &options).unwrap();
        let unlimited = CompareOptions::new().state_pair_limit(None);
        let error = left.compare_with_options(&right, &unlimited).unwrap_err();
        assert!(
            matches!(
                error,
                CompareError::CacheLimitExceeded {
                    limit: Some(1_048_576),
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(
            error.to_string().contains("lazy DFA cache limit"),
            "{error}"
        );
    }

    #[test]
    fn cache_errors_identify_the_exhausted_pattern() {
        let small = crate::CompileOptions::new()
            .dfa_size_limit(Some(256 * 1024))
            .dfa_kind(crate::DfaKind::Auto);
        let large = Pattern::with_options("(a|b)*a(a|b){20}", &small).unwrap();
        // The right side's full DFA is small; only the left side is lazy.
        let eager = Pattern::new("[ab]{21,}").unwrap();
        assert!(large.is_lazy() && !eager.is_lazy());
        let options = CompareOptions::new().state_pair_limit(None);
        for (left, right, side) in [(&large, &eager, Side::Left), (&eager, &large, Side::Right)] {
            let expected = CompareError::CacheLimitExceeded {
                side,
                limit: Some(256 * 1024),
            };
            assert_eq!(
                left.compare_with_options(right, &options),
                Err(expected.clone())
            );
            assert_eq!(
                left.relate_with_options(right, &options),
                Err(expected.clone())
            );
        }
        // `eager` is a superset of `large`, and proving it needs all of the
        // states of `large`, the right pattern here. Errors must name it.
        assert_eq!(
            eager.is_superset_with_options(&large, &options),
            Err(CompareError::CacheLimitExceeded {
                side: Side::Right,
                limit: Some(256 * 1024),
            })
        );
        // Proving `large` is a subset of `eager` needs all of its states.
        assert_eq!(
            large.shortest_difference_with_options(&eager, &options),
            Err(CompareError::CacheLimitExceeded {
                side: Side::Left,
                limit: Some(256 * 1024),
            })
        );
    }

    #[test]
    fn single_region_searches_skip_irrelevant_pairs() {
        // The right pattern's DFA has over 1,000 states, but once the left
        // pattern's DFA is dead, no string in the left minus the right or in
        // the intersection can follow.
        let small = Pattern::new("abc").unwrap();
        let large = Pattern::new("abc|[a-z]{1000}").unwrap();
        let disjoint = Pattern::new("[0-9]{1000}").unwrap();
        let options = CompareOptions::new().state_pair_limit(Some(100));
        assert_eq!(
            small.shortest_difference_with_options(&large, &options),
            Ok(None)
        );
        assert_eq!(
            small.shortest_intersection_with_options(&disjoint, &options),
            Ok(None)
        );
        // Finding right-minus-left strings must follow the right pattern alone.
        assert_eq!(
            small.relate_with_options(&large, &options),
            Err(CompareError::StateLimitExceeded { limit: 100 })
        );
    }

    #[test]
    fn single_region_searches_skip_irrelevant_lazy_pairs() {
        // The right pattern's full DFA has about 2^21 states, so it is lazy.
        let options = crate::CompileOptions::new().dfa_kind(crate::DfaKind::Auto);
        let small = Pattern::new("abc").unwrap();
        let large = Pattern::with_options("abc|(a|b)*a(a|b){20}", &options).unwrap();
        let digits = Pattern::new("[0-9]{3}").unwrap();
        assert!(large.is_lazy());
        let limit = CompareOptions::new().state_pair_limit(Some(100));
        assert_eq!(
            small.shortest_difference_with_options(&large, &limit),
            Ok(None)
        );
        assert_eq!(
            digits.shortest_intersection_with_options(&large, &limit),
            Ok(None)
        );
        assert_eq!(
            large.shortest_intersection_with_options(&digits, &limit),
            Ok(None)
        );
    }

    #[test]
    fn swapping_patterns_mirrors_results() {
        for (left, right) in [
            ("foo", ".*foo.*"),
            (r"\w", "[a-z]"),
            ("a*", "aa*|b"),
            ("[0-9]+", "[0-9]{1,2}"),
            (".+", "[^a]+"),
            ("a*b*", "b*a*"),
            ("(?i)ab", "a[bB]"),
            ("é+", "(?:é|e\u{301})+"),
        ] {
            let left = Pattern::new(left).unwrap();
            let right = Pattern::new(right).unwrap();
            let forward = left.relate(&right).unwrap();
            let backward = right.relate(&left).unwrap();
            assert_eq!(backward.left_minus_right, forward.right_minus_left);
            assert_eq!(backward.right_minus_left, forward.left_minus_right);
            assert_eq!(backward.intersection, forward.intersection);
            assert_eq!(
                left.shortest_intersection(&right).unwrap(),
                right.shortest_intersection(&left).unwrap()
            );
            let mirrored = match left.compare(&right).unwrap() {
                Comparison::Equivalent => Comparison::Equivalent,
                Comparison::Different(Counterexample { input, matched_by }) => {
                    Comparison::Different(Counterexample {
                        input,
                        matched_by: match matched_by {
                            Side::Left => Side::Right,
                            Side::Right => Side::Left,
                        },
                    })
                }
            };
            assert_eq!(right.compare(&left).unwrap(), mirrored);
        }
    }

    #[test]
    fn single_region_searches_stop_at_the_first_example() {
        // Proving `[0-9]{1000}` has no common string with `[0-9]+` would need
        // over 1,000 pairs, but a left-minus-right string is found at once.
        let left = Pattern::new("[0-9]+").unwrap();
        let right = Pattern::new("[0-9]{1000}").unwrap();
        let options = CompareOptions::new().state_pair_limit(Some(100));
        assert_eq!(
            left.shortest_difference_with_options(&right, &options),
            Ok(Some("0".to_owned()))
        );
        assert_eq!(
            right.shortest_difference_with_options(&left, &options),
            Err(CompareError::StateLimitExceeded { limit: 100 })
        );
    }

    #[test]
    fn relations_report_each_region() {
        for (left, right, left_minus_right, right_minus_left, intersection, containment) in [
            (
                "ab",
                "ab|ac",
                None,
                Some("ac"),
                Some("ab"),
                Containment::Subset,
            ),
            (
                "ab|ac",
                "ab",
                Some("ac"),
                None,
                Some("ab"),
                Containment::Superset,
            ),
            (
                "a(b|c)",
                "ab|ac",
                None,
                None,
                Some("ab"),
                Containment::Equal,
            ),
            (
                "a+",
                "b+",
                Some("a"),
                Some("b"),
                None,
                Containment::Incomparable,
            ),
            ("[a&&b]", "a", None, Some("a"), None, Containment::Subset),
            ("[a&&b]", "[a&&b]", None, None, None, Containment::Equal),
            (
                "a*",
                "aa*|b",
                Some(""),
                Some("b"),
                Some("a"),
                Containment::Incomparable,
            ),
        ] {
            let relation = Pattern::new(left)
                .unwrap()
                .relate(&Pattern::new(right).unwrap())
                .unwrap();
            assert_eq!(
                relation,
                Relation {
                    left_minus_right: left_minus_right.map(str::to_owned),
                    right_minus_left: right_minus_left.map(str::to_owned),
                    intersection: intersection.map(str::to_owned),
                },
                "{left:?} vs {right:?}"
            );
            assert_eq!(relation.containment(), containment, "{left:?} vs {right:?}");
            assert_eq!(relation.is_disjoint(), intersection.is_none());
        }
    }

    #[test]
    fn reconstructs_long_witnesses() {
        let left = Pattern::new("a{40}").unwrap();
        let right = Pattern::new("a{41}").unwrap();
        assert_eq!(
            left.compare(&right).unwrap(),
            Comparison::Different(Counterexample {
                input: "a".repeat(40),
                matched_by: Side::Left,
            }),
        );
    }

    #[test]
    fn no_shorter_utf8_input_distinguishes_the_patterns() {
        // Exhaust all byte strings shorter than each witness, checking valid
        // UTF-8 inputs with the separate whole-string matching operation.
        fn check_shorter(left: &Pattern, right: &Pattern, bytes: &mut Vec<u8>, length: usize) {
            if bytes.len() >= length {
                return;
            }
            if let Ok(input) = std::str::from_utf8(bytes) {
                assert_eq!(left.is_match(input), right.is_match(input), "{input:?}");
            }
            if bytes.len() + 1 < length {
                for byte in u8::MIN..=u8::MAX {
                    bytes.push(byte);
                    check_shorter(left, right, bytes, length);
                    bytes.pop();
                }
            }
        }

        for (left, right, length) in [
            ("abc", "abd", 3),
            ("猫", "[a&&b]", 3),
            ("é|ab", "[a&&b]", 2),
            (r"a\x00", "[a&&b]", 2),
            ("[ab]*a[ab]{2}", "[a&&b]", 3),
        ] {
            let left = Pattern::new(left).unwrap();
            let right = Pattern::new(right).unwrap();
            let Comparison::Different(example) = left.compare(&right).unwrap() else {
                panic!("expected a counterexample");
            };
            assert_eq!(example.input.len(), length);
            assert_ne!(
                left.is_match(&example.input),
                right.is_match(&example.input)
            );
            check_shorter(&left, &right, &mut Vec::new(), length);
        }
    }
}
