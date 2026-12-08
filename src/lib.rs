//! Compare regular expressions by the strings they match.
//!
//! This crate decides whether two regular expressions match exactly the same
//! strings and, when they do not, finds a shortest string that tells them apart.
//! It also answers how they relate: whether one matches a subset of the other's
//! strings, whether they share any string, and a shortest example of each
//! difference. Answers are exact. They come from exploring the patterns'
//! automata, not from sampling inputs, so "equivalent" means equivalent for every
//! possible input.
//!
//! The `vk` command-line tool, built with the default `cli` feature, exposes the
//! same comparisons; see the [README] for its usage.
//!
//! # Quick start
//!
//! ```
//! use replicant_regex::{Comparison, Counterexample, Pattern, Side};
//!
//! let old = Pattern::new(r"[0-9]{3}-[0-9]{4}")?;
//! let new = Pattern::new(r"\d{3}-\d{4}")?;
//!
//! // `\d` matches any Unicode decimal digit, not just ASCII ones.
//! assert_eq!(
//!     old.compare(&new)?,
//!     Comparison::Different(Counterexample {
//!         input: "000-000٠".to_owned(),
//!         matched_by: Side::Right,
//!     }),
//! );
//!
//! // The new pattern accepts everything the old one did, and more.
//! assert!(old.is_subset(&new)?);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # What you can ask
//!
//! Every comparison method is called on one [`Pattern`] (the *left* pattern)
//! with another as its argument (the *right* pattern).
//!
//! | Question | Method | Answer |
//! | --- | --- | --- |
//! | Does this string match? | [`Pattern::is_match`] | `bool` |
//! | Do they match the same strings? | [`Pattern::is_equivalent`] | `bool` |
//! | …and if not, where do they differ? | [`Pattern::compare`] | [`Comparison`], with a shortest [`Counterexample`] |
//! | How do they relate overall? | [`Pattern::relate`] | [`Relation`]: a shortest example of the left minus the right, the right minus the left, and the intersection |
//! | Is every left string a right string? | [`Pattern::is_subset`], [`Pattern::shortest_difference`] | `bool`, or a shortest string in the left minus the right |
//! | Is every right string a left string? | [`Pattern::is_superset`] | `bool` |
//! | Do they share any string? | [`Pattern::is_disjoint`], [`Pattern::shortest_intersection`] | `bool`, or a shortest common string |
//!
//! [`Relation::containment`] summarizes inclusion as [`Containment::Equal`],
//! [`Subset`](Containment::Subset), [`Superset`](Containment::Superset), or
//! [`Incomparable`](Containment::Incomparable). Whether the patterns share a
//! string is a separate question, answered by [`Relation::is_disjoint`]: a
//! pattern that matches nothing is both a subset of every pattern and disjoint
//! from it.
//!
//! ```
//! use replicant_regex::{Containment, Pattern};
//!
//! let ab = Pattern::new("ab")?;
//! let ab_or_ac = Pattern::new("ab|ac")?;
//! let relation = ab.relate(&ab_or_ac)?;
//! assert_eq!(relation.containment(), Containment::Subset);
//! assert_eq!(relation.left_minus_right, None);
//! assert_eq!(relation.right_minus_left.as_deref(), Some("ac"));
//! assert_eq!(relation.intersection.as_deref(), Some("ab"));
//! assert!(!relation.is_disjoint());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`Pattern::compare`] and the single-property methods stop at the first
//! example they need, so a difference is usually found quickly. Proving that no
//! example exists, for instance that two patterns are equivalent or that one is
//! a subset of the other, explores every relevant pair of states.
//! [`Pattern::relate`] looks for all three regions at once and only stops early
//! if it finds an example of each.
//!
//! # Matching semantics
//!
//! A pattern matches a string only if it matches the *entire* string, as with
//! Python's `re.fullmatch` or Java's `String::matches`, even without `^` and `$`.
//! This differs from [`regex::Regex::is_match`], which matches anywhere in the
//! input. Inputs are UTF-8 strings, and comparisons consider every UTF-8 string.
//!
//! Patterns use [Rust regex syntax], with the meanings that syntax gives them:
//!
//! - `.` does not match `\n` unless the `s` flag is set, as in `(?s:.)`.
//! - `\d`, `\w`, `\s`, and case-insensitive matching are Unicode-aware unless the
//!   `u` flag is cleared, as in `(?-u:\w)`.
//! - `^` and `$` match only at the start and end of the input unless the `m`
//!   flag is set.
//! - Strings are compared as sequences of code points without Unicode
//!   normalization, so a precomposed `é` and `e` followed by a combining accent
//!   are different strings.
//!
//! ```
//! use replicant_regex::{Comparison, Pattern};
//!
//! let pattern = Pattern::new("ab|ac")?;
//! assert!(pattern.is_match("ab"));
//! assert!(!pattern.is_match("xab")); // must match the whole input
//!
//! let dot = Pattern::new(".")?;
//! let any = Pattern::new("(?s:.)")?;
//! let Comparison::Different(example) = dot.compare(&any)? else { unreachable!() };
//! assert_eq!(example.input, "\n");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Some features cannot be expressed by a finite automaton, or not over every
//! UTF-8 string, and are rejected with a [`CompileError`]: backreferences,
//! lookaround, Unicode word boundaries, and patterns that can match invalid
//! UTF-8. ASCII word boundaries are supported as `(?-u:\b)` and `(?-u:\B)`.
//!
//! ```
//! use replicant_regex::Pattern;
//!
//! assert!(Pattern::new(r"\bcat\b").is_err());
//! assert!(Pattern::new(r"(?-u:\b)cat(?-u:\b)").is_ok());
//! ```
//!
//! # Counterexamples
//!
//! Every example string a method returns is a *shortest* one in its region,
//! measured in UTF-8 bytes. It may be the empty string. Among equally short
//! strings, the most readable is chosen: strings are compared byte by byte,
//! preferring lowercase ASCII letters, then uppercase letters, digits, space,
//! other printable ASCII, non-ASCII bytes, `\t`, `\n`, and `\r`, and finally other
//! control bytes. Results are deterministic.
//!
//! ```
//! use replicant_regex::{Comparison, Pattern};
//!
//! let any = Pattern::new(".")?;
//! let lower = Pattern::new("[a-z]")?;
//! let Comparison::Different(example) = any.compare(&lower)? else { unreachable!() };
//! assert_eq!(example.input, "A"); // not "\0", which is also one byte
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Resource limits
//!
//! Comparison is exact, so some pairs of patterns are expensive: a pattern's
//! automaton can be exponentially larger than the pattern, and a comparison
//! may need to explore many pairs of states. Every resource has a limit, and
//! exceeding one is reported as an error rather than a guess:
//!
//! - [`CompileOptions`] limits the memory used to compile a pattern, 10 MiB for
//!   each stage by default, and returns [`CompileError`] when a limit is
//!   exceeded.
//! - [`CompareOptions`] limits the number of state pairs a comparison stores,
//!   100,000 by default, and returns [`CompareError`] when it is exceeded.
//!
//! An error never means "no": it means the answer could not be determined
//! within the limits. Raise or disable a limit to try again.
//!
//! [`DfaKind`] chooses how patterns are compiled. The default builds a full DFA,
//! which matches and compares quickly. A lazy DFA builds only the states a
//! comparison reaches, so patterns too large to compile fully can still be
//! compared when they differ on a short input. Proving equivalence, or finding a
//! long counterexample, still needs most of the states. [`DfaKind::Auto`] tries
//! a full DFA and falls back to a lazy one; [`DfaKind::Lazy`] skips the full
//! build.
//!
//! ```
//! use replicant_regex::{CompileOptions, Comparison, Counterexample, DfaKind, Pattern, Side};
//!
//! // The full DFA for this pattern has about 2^21 states.
//! let large = "(a|b)*a(a|b){20}";
//! assert!(Pattern::new(large).is_err());
//!
//! let options = CompileOptions::new().dfa_kind(DfaKind::Lazy);
//! let large = Pattern::with_options(large, &options)?;
//! assert!(large.is_lazy());
//! // The patterns differ on a one-character input, found after a few states.
//! assert_eq!(
//!     large.compare(&Pattern::new("c")?)?,
//!     Comparison::Different(Counterexample {
//!         input: "c".to_owned(),
//!         matched_by: Side::Right,
//!     }),
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Features
//!
//! - `cli` (default): builds the `vk` binary and enables its dependencies. The
//!   library does not need it; depend on the crate with
//!   `default-features = false` to leave it out.
//!
//! [README]: https://github.com/nextonesfaster/replicant#readme
//! [Rust regex syntax]: https://docs.rs/regex/latest/regex/#syntax
//! [`regex::Regex::is_match`]: https://docs.rs/regex/latest/regex/struct.Regex.html#method.is_match

mod compare;

pub use compare::{
    CompareError, CompareOptions, Comparison, Containment, Counterexample, Relation, Side,
};

use std::{error::Error, fmt};

use regex_automata::{
    Anchored, Input, MatchKind,
    dfa::{Automaton, StartKind, dense},
    hybrid,
    nfa::thompson,
    util::{primitives::StateID, start},
};

use compare::{EagerWalk, Found, Goal, LazyWalk, Regions};
use regex_syntax::hir::{Hir, Look};

const DEFAULT_COMPILE_SIZE_LIMIT: usize = 10 * 1024 * 1024;

/// Configuration for compiling a [`Pattern`].
///
/// Options are set with chained methods, each of which takes and returns the
/// configuration. `get_*` methods read them back.
///
/// Each size limit defaults to 10 MiB. `None` disables the corresponding limit.
/// The limits apply independently and do not bound total process memory.
///
/// By default, patterns are compiled to a full DFA, and exceeding the DFA or
/// determinization size limit is an error. [`dfa_kind`](Self::dfa_kind)
/// selects a lazy DFA instead, either as a fallback or always.
///
/// # Examples
///
/// ```
/// use replicant_regex::{CompileOptions, Pattern};
///
/// use replicant_regex::DfaKind;
///
/// let options = CompileOptions::new()
///     .dfa_size_limit(Some(64 * 1024 * 1024))
///     .dfa_kind(DfaKind::Auto);
/// assert_eq!(options.get_dfa_size_limit(), Some(64 * 1024 * 1024));
/// let pattern = Pattern::with_options("a(b|c)*", &options)?;
/// assert!(pattern.is_match("abc"));
/// # Ok::<(), replicant_regex::CompileError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileOptions {
    nfa_size_limit: Option<usize>,
    dfa_size_limit: Option<usize>,
    determinize_size_limit: Option<usize>,
    dfa_kind: DfaKind,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            nfa_size_limit: Some(DEFAULT_COMPILE_SIZE_LIMIT),
            dfa_size_limit: Some(DEFAULT_COMPILE_SIZE_LIMIT),
            determinize_size_limit: Some(DEFAULT_COMPILE_SIZE_LIMIT),
            dfa_kind: DfaKind::Full,
        }
    }
}

impl CompileOptions {
    /// Returns the default configuration. Same as [`Default::default`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the size limit, in bytes, for the nondeterministic finite
    /// automaton (NFA). Defaults to 10 MiB; `None` disables it.
    #[must_use]
    pub fn nfa_size_limit(mut self, bytes: Option<usize>) -> Self {
        self.nfa_size_limit = bytes;
        self
    }

    /// Sets the size limit, in bytes, for the deterministic finite automaton
    /// (DFA). Defaults to 10 MiB; `None` disables it.
    ///
    /// For a lazy DFA (see [`DfaKind`]), this limits its cache of states
    /// instead.
    #[must_use]
    pub fn dfa_size_limit(mut self, bytes: Option<usize>) -> Self {
        self.dfa_size_limit = bytes;
        self
    }

    /// Sets the size limit, in bytes, for auxiliary memory used to construct
    /// the full DFA. Defaults to 10 MiB; `None` disables it.
    ///
    /// This excludes memory occupied by the DFA itself. With [`DfaKind::Auto`],
    /// exceeding it makes the pattern fall back to a lazy DFA rather than
    /// failing. It does not apply to [`DfaKind::Lazy`].
    #[must_use]
    pub fn determinize_size_limit(mut self, bytes: Option<usize>) -> Self {
        self.determinize_size_limit = bytes;
        self
    }

    /// Sets which kind of DFA to compile to. Defaults to [`DfaKind::Full`].
    ///
    /// See [`DfaKind`] for the trade-offs.
    #[must_use]
    pub fn dfa_kind(mut self, kind: DfaKind) -> Self {
        self.dfa_kind = kind;
        self
    }

    /// Returns the NFA size limit, in bytes.
    #[must_use]
    pub fn get_nfa_size_limit(&self) -> Option<usize> {
        self.nfa_size_limit
    }

    /// Returns the DFA size limit, in bytes.
    #[must_use]
    pub fn get_dfa_size_limit(&self) -> Option<usize> {
        self.dfa_size_limit
    }

    /// Returns the determinization size limit, in bytes.
    #[must_use]
    pub fn get_determinize_size_limit(&self) -> Option<usize> {
        self.determinize_size_limit
    }

    /// Returns which kind of DFA patterns are compiled to.
    #[must_use]
    pub fn get_dfa_kind(&self) -> DfaKind {
        self.dfa_kind
    }
}

/// Which kind of deterministic finite automaton (DFA) a [`Pattern`] is
/// compiled to.
///
/// A full DFA is built up front and then matches and compares quickly. A lazy
/// DFA builds only the states that matching or a comparison reaches, so a
/// pattern too large to compile fully can still be compared when the patterns
/// differ on a short input. Proving equivalence or finding a long
/// counterexample visits most states anyway, and lazy states use more memory
/// than full ones, so such comparisons can fail with a lazy DFA where a full
/// one succeeds.
///
/// Lazy DFAs have costs to weigh before choosing them:
///
/// - Errors move from compilation to comparison. A pattern that would have
///   failed with [`CompileError`] may compile and then fail with
///   [`CompareError::CacheLimitExceeded`], so the size limits no longer reject
///   expensive patterns up front.
/// - [`Pattern::is_match`] is much slower on a lazy pattern than on a full
///   DFA. Use [`Pattern::is_lazy`] to check which one was built.
/// - Each comparison may use up to the DFA size limit of cache per lazy
///   pattern.
///
/// Errors other than size limits, such as unsupported Unicode word
/// boundaries, are reported for every kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DfaKind {
    /// Always build a full DFA. Exceeding the DFA or determinization size
    /// limit is an error. This is the default.
    #[default]
    Full,
    /// Build a full DFA, and fall back to a lazy DFA if it exceeds the DFA or
    /// determinization size limit.
    ///
    /// Results are never worse than with [`Full`](Self::Full), but each
    /// fallback first spends up to the compilation limits on the failed full
    /// build. If the lazy DFA cannot be built either, for example because the
    /// DFA size limit is below its minimum cache size, the full DFA's error is
    /// reported.
    Auto,
    /// Always build a lazy DFA, skipping the full build.
    ///
    /// This avoids the cost of a full build that is expected to fail or is not
    /// needed, for example when the patterns are expected to differ on a short
    /// input or the size limits are raised. The determinization size limit does
    /// not apply.
    Lazy,
}

/// A compiled regular expression that matches entire UTF-8 strings.
///
/// A match must span the entire input, even when the expression has no anchors.
/// Unicode normalization is not performed.
///
/// Patterns use [Rust regex syntax]. Backreferences, lookaround, Unicode word
/// boundaries, and expressions that can match invalid UTF-8 are not supported.
/// ASCII word boundaries can be written as `(?-u:\b)` and `(?-u:\B)`.
///
/// [Rust regex syntax]: https://docs.rs/regex/latest/regex/#syntax
#[derive(Debug)]
pub struct Pattern {
    engine: Engine,
}

#[derive(Debug)]
// Boxing the variants shrinks `Pattern` from ~1.4 KB to 32 bytes but slows
// eager `is_match` by ~15-25%: LLVM can hoist the transition-table pointer out
// of the loop when the DFA is reached through `&self`, but not through a `Box`.
// Patterns are long-lived and own far more heap memory than their inline size.
#[expect(
    clippy::large_enum_variant,
    reason = "boxing measurably slows eager matching; see comment above"
)]
enum Engine {
    /// A fully built DFA.
    Eager {
        dfa: dense::DFA<Vec<u32>>,
        start: StateID,
    },
    /// A lazily built DFA, used when the full DFA exceeds a size limit.
    Lazy {
        /// Gives up rather than clearing its cache, so that state IDs stored
        /// during a comparison remain valid.
        compare: hybrid::dfa::DFA,
        /// Clears its cache when full. Matching holds one state at a time, so
        /// it can always continue.
        search: hybrid::dfa::DFA,
        cache_limit: Option<usize>,
    },
}

impl Pattern {
    /// Creates a pattern using the default compilation options.
    ///
    /// See [`CompileOptions`] for the default limits and [`Pattern::with_options`]
    /// to configure them.
    ///
    /// # Errors
    ///
    /// Returns an error if the expression is invalid, uses an unsupported
    /// feature, or exceeds a compilation limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let pattern = Pattern::new("ab|ac")?;
    /// assert!(pattern.is_match("ab"));
    /// assert!(!pattern.is_match("zab"));
    /// # Ok::<(), replicant_regex::CompileError>(())
    /// ```
    pub fn new(pattern: &str) -> Result<Self, CompileError> {
        Self::with_options(pattern, &CompileOptions::default())
    }

    /// Creates a pattern using the given compilation options.
    ///
    /// # Errors
    ///
    /// Returns an error if the expression is invalid, uses an unsupported
    /// feature, or exceeds a configured compilation limit. With
    /// [`DfaKind::Auto`], exceeding a DFA size limit falls back to a lazy DFA
    /// instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{CompileOptions, Pattern};
    ///
    /// let options = CompileOptions::new().dfa_size_limit(Some(64 * 1024 * 1024));
    /// let pattern = Pattern::with_options("a(b|c)*", &options)?;
    /// assert!(pattern.is_match("abc"));
    /// # Ok::<(), replicant_regex::CompileError>(())
    /// ```
    pub fn with_options(pattern: &str, options: &CompileOptions) -> Result<Self, CompileError> {
        let hir = regex_syntax::Parser::new()
            .parse(pattern)
            .map_err(|error| CompileError::Syntax(error.to_string()))?;
        // Anchor the parsed expression instead of wrapping its source. In
        // extended mode, a trailing comment could otherwise swallow the end
        // anchor. Absolute anchors also remain absolute under multiline mode.
        //
        // Matching and comparison only check acceptance at end of input, so
        // the end anchor does not change any result. It is kept so that the
        // DFA itself has whole-string semantics; removing it passes all tests.
        let hir = Hir::concat(vec![Hir::look(Look::Start), hir, Hir::look(Look::End)]);
        let nfa = thompson::Compiler::new()
            .configure(
                thompson::Config::new()
                    .utf8(true)
                    .which_captures(thompson::WhichCaptures::None)
                    .nfa_size_limit(options.nfa_size_limit),
            )
            .build_from_hir(&hir)
            .map_err(|error| CompileError::Nfa(error.to_string()))?;
        if options.dfa_kind == DfaKind::Lazy {
            let engine = Self::lazy(nfa, options.dfa_size_limit).map_err(CompileError::Dfa)?;
            return Ok(Self { engine });
        }
        let dfa = dense::Builder::new()
            .configure(
                dense::Config::new()
                    .start_kind(StartKind::Anchored)
                    .match_kind(MatchKind::All)
                    .unicode_word_boundary(false)
                    .dfa_size_limit(options.dfa_size_limit)
                    .determinize_size_limit(options.determinize_size_limit),
            )
            .build_from_nfa(&nfa);
        let engine = match dfa {
            Ok(dfa) => {
                // The builder enables anchored starts and has no quit bytes.
                // With no look-behind byte, this start configuration cannot fail.
                let start = dfa
                    .start_state_forward(&Input::new("").anchored(Anchored::Yes))
                    .expect("DFA supports anchored matching at the start of input");
                Engine::Eager { dfa, start }
            }
            // Only size limits trigger the fallback. Unsupported features,
            // such as Unicode word boundaries, remain errors.
            Err(error) if options.dfa_kind == DfaKind::Auto && error.is_size_limit_exceeded() => {
                Self::lazy(nfa, options.dfa_size_limit)
                    .map_err(|_| CompileError::Dfa(error.to_string()))?
            }
            Err(error) => return Err(CompileError::Dfa(error.to_string())),
        };
        Ok(Self { engine })
    }

    /// Builds lazy DFAs whose caches are limited to `cache_limit` bytes.
    ///
    /// Fails with a diagnostic if the limit is below the minimum the NFA
    /// requires or the pattern uses an unsupported feature.
    fn lazy(nfa: thompson::NFA, cache_limit: Option<usize>) -> Result<Engine, String> {
        let config = hybrid::dfa::Config::new()
            .match_kind(MatchKind::All)
            .unicode_word_boundary(false)
            .cache_capacity(cache_limit.unwrap_or(usize::MAX));
        let compare = hybrid::dfa::Builder::new()
            .configure(config.clone().minimum_cache_clear_count(Some(0)))
            .build_from_nfa(nfa.clone())
            .map_err(|error| error.to_string())?;
        let search = hybrid::dfa::Builder::new()
            .configure(config)
            .build_from_nfa(nfa)
            .map_err(|error| error.to_string())?;
        Ok(Engine::Lazy {
            compare,
            search,
            cache_limit,
        })
    }

    /// Returns `true` if the pattern was compiled to a lazy DFA.
    ///
    /// This happens with [`DfaKind::Lazy`], and with [`DfaKind::Auto`] when the
    /// full DFA exceeds a size limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{CompileOptions, Pattern};
    ///
    /// use replicant_regex::DfaKind;
    ///
    /// let options = CompileOptions::new().dfa_kind(DfaKind::Auto);
    /// assert!(!Pattern::with_options("a(b|c)*", &options)?.is_lazy());
    /// // The full DFA for this pattern has about 2^21 states.
    /// let large = Pattern::with_options("(a|b)*a(a|b){20}", &options)?;
    /// assert!(large.is_lazy());
    /// assert!(large.is_match("abbbbbbbbbbbbbbbbbbbb"));
    ///
    /// assert!(Pattern::new("(a|b)*a(a|b){20}").is_err());
    ///
    /// let lazy = CompileOptions::new().dfa_kind(DfaKind::Lazy);
    /// assert!(Pattern::with_options("a(b|c)*", &lazy)?.is_lazy());
    /// # Ok::<(), replicant_regex::CompileError>(())
    /// ```
    #[must_use]
    pub fn is_lazy(&self) -> bool {
        matches!(self.engine, Engine::Lazy { .. })
    }

    /// Returns `true` if the pattern matches the entire input.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let pattern = Pattern::new("a*")?;
    /// assert!(pattern.is_match(""));
    /// assert!(pattern.is_match("aaa"));
    /// assert!(!pattern.is_match("aaab"));
    /// # Ok::<(), replicant_regex::CompileError>(())
    /// ```
    pub fn is_match(&self, input: &str) -> bool {
        match &self.engine {
            Engine::Eager { dfa, start } => {
                let mut state = *start;
                for byte in input.bytes() {
                    state = dfa.next_state(state, byte);
                }
                // regex-automata delays acceptance by one transition. End of
                // input is a distinct symbol, not a byte, and must be checked
                // even for "".
                dfa.is_match_state(dfa.next_eoi_state(state))
            }
            Engine::Lazy { search, .. } => {
                // This DFA has no quit bytes and may clear its cache, so its
                // transitions cannot fail.
                const INFALLIBLE: &str = "lazy DFA without quit bytes can always continue";
                let mut cache = search.create_cache();
                let config = start::Config::new().anchored(Anchored::Yes);
                let mut state = search.start_state(&mut cache, &config).expect(INFALLIBLE);
                for byte in input.bytes() {
                    state = search
                        .next_state(&mut cache, state, byte)
                        .expect(INFALLIBLE);
                }
                search
                    .next_eoi_state(&mut cache, state)
                    .expect(INFALLIBLE)
                    .is_match()
            }
        }
    }

    /// Returns `true` if both patterns match exactly the same UTF-8 strings.
    ///
    /// Uses the default [`CompareOptions`]. Equivalence is determined by
    /// exploring reachable pairs of DFA states, not by sampling input strings.
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let left = Pattern::new("ab|ac")?;
    /// let right = Pattern::new("a(b|c)")?;
    /// assert!(left.is_equivalent(&right)?);
    ///
    /// let different = Pattern::new("a(b|c)*")?;
    /// assert!(!left.is_equivalent(&different)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_equivalent(&self, other: &Self) -> Result<bool, CompareError> {
        self.is_equivalent_with_options(other, &CompareOptions::default())
    }

    /// Returns whether both patterns match exactly the same UTF-8 strings,
    /// using the given comparison options.
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{CompareOptions, Pattern};
    ///
    /// let options = CompareOptions::new().state_pair_limit(Some(1_000_000));
    /// let left = Pattern::new("a*")?;
    /// let right = Pattern::new("(?:aa*|)")?;
    /// assert!(left.is_equivalent_with_options(&right, &options)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_equivalent_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<bool, CompareError> {
        Ok(matches!(
            self.compare_with_options(other, options)?,
            Comparison::Equivalent
        ))
    }

    /// Compares two patterns, returning a shortest counterexample if they differ.
    ///
    /// Uses the default [`CompareOptions`]. Counterexample length is measured in
    /// UTF-8 bytes. [`Side::Left`] refers to `self`; [`Side::Right`] refers to `other`.
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{Comparison, Counterexample, Pattern, Side};
    ///
    /// let left = Pattern::new("(ab|ac)*")?;
    /// let right = Pattern::new("a(b|c)*")?;
    /// assert_eq!(left.compare(&right)?, Comparison::Different(Counterexample {
    ///     input: String::new(),
    ///     matched_by: Side::Left,
    /// }));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn compare(&self, other: &Self) -> Result<Comparison, CompareError> {
        self.compare_with_options(other, &CompareOptions::default())
    }

    /// Compares two patterns using the given options.
    ///
    /// Returns [`Comparison::Equivalent`] if both patterns match exactly the same
    /// UTF-8 strings. Otherwise returns [`Comparison::Different`] with a shortest
    /// counterexample, measured in UTF-8 bytes, and the side that matches it.
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    pub fn compare_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<Comparison, CompareError> {
        let goal = Goal {
            regions: Regions::DIFFERENCES,
            first_only: true,
        };
        let found = self.search(other, options, goal)?;
        let difference = match (found.left_minus_right, found.right_minus_left) {
            (Some(input), _) => Some((input, Side::Left)),
            (None, Some(input)) => Some((input, Side::Right)),
            (None, None) => None,
        };
        Ok(match difference {
            Some((input, matched_by)) => {
                Comparison::Different(Counterexample { input, matched_by })
            }
            None => Comparison::Equivalent,
        })
    }

    /// Returns how the two patterns' languages relate, with a shortest example
    /// of each region.
    ///
    /// Uses the default [`CompareOptions`]. Unlike [`compare`](Self::compare),
    /// which stops at the first difference, this searches until it has found
    /// every non-empty region or explored every reachable pair of states.
    /// Proving that a region is empty, for example that one pattern is a
    /// subset of the other, explores as much as proving equivalence.
    ///
    /// To check a single property, [`is_subset`](Self::is_subset),
    /// [`is_superset`](Self::is_superset), [`is_disjoint`](Self::is_disjoint),
    /// [`shortest_difference`](Self::shortest_difference), and
    /// [`shortest_intersection`](Self::shortest_intersection) can stop sooner.
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache. No partial result is returned.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::{Containment, Pattern, Relation};
    ///
    /// let left = Pattern::new("ab")?;
    /// let right = Pattern::new("ab|ac")?;
    /// let relation = left.relate(&right)?;
    /// assert_eq!(relation, Relation {
    ///     left_minus_right: None,
    ///     right_minus_left: Some("ac".to_owned()),
    ///     intersection: Some("ab".to_owned()),
    /// });
    /// assert_eq!(relation.containment(), Containment::Subset);
    /// assert!(!relation.is_disjoint());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn relate(&self, other: &Self) -> Result<Relation, CompareError> {
        self.relate_with_options(other, &CompareOptions::default())
    }

    /// Returns how the two patterns' languages relate, using the given
    /// comparison options.
    ///
    /// See [`relate`](Self::relate).
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache. No partial result is returned.
    pub fn relate_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<Relation, CompareError> {
        let goal = Goal {
            regions: Regions::ALL,
            first_only: false,
        };
        let Found {
            left_minus_right,
            right_minus_left,
            intersection,
        } = self.search(other, options, goal)?;
        Ok(Relation {
            left_minus_right,
            right_minus_left,
            intersection,
        })
    }

    /// Returns a shortest string matched by this pattern but not `other`, or
    /// `None` if this pattern is a subset of `other` (including equal to it).
    ///
    /// The result is the same as [`Relation::left_minus_right`] from
    /// [`relate`](Self::relate), but the search stops at the first such string,
    /// so disproving a subset can be much faster. Proving one still explores
    /// every pair of states from which this pattern can still match. Swap the
    /// receiver and argument to find a string matched by `other` but not this
    /// pattern.
    ///
    /// Uses the default [`CompareOptions`].
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let old = Pattern::new("[a-z]+")?;
    /// let new = Pattern::new("[a-z0-9]+")?;
    /// // `new` accepts everything `old` did...
    /// assert_eq!(old.shortest_difference(&new)?, None);
    /// // ...and more.
    /// assert_eq!(new.shortest_difference(&old)?.as_deref(), Some("0"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shortest_difference(&self, other: &Self) -> Result<Option<String>, CompareError> {
        self.shortest_difference_with_options(other, &CompareOptions::default())
    }

    /// Returns a shortest string matched by this pattern but not `other`, using
    /// the given comparison options.
    ///
    /// See [`shortest_difference`](Self::shortest_difference).
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    pub fn shortest_difference_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<Option<String>, CompareError> {
        let goal = Goal {
            regions: Regions {
                left_minus_right: true,
                ..Regions::default()
            },
            first_only: true,
        };
        Ok(self.search(other, options, goal)?.left_minus_right)
    }

    /// Returns a shortest string matched by both patterns, or `None` if they
    /// are disjoint.
    ///
    /// The result is the same as [`Relation::intersection`] from
    /// [`relate`](Self::relate), but the search stops at the first such string
    /// and skips pairs of states from which either pattern can no longer match.
    /// The result does not depend on the order of the patterns.
    ///
    /// Uses the default [`CompareOptions`].
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let digits = Pattern::new("[0-9]+")?;
    /// let hex = Pattern::new("0x[0-9a-f]+")?;
    /// assert_eq!(digits.shortest_intersection(&hex)?, None);
    ///
    /// let small = Pattern::new("[0-9]{1,2}")?;
    /// assert_eq!(digits.shortest_intersection(&small)?.as_deref(), Some("0"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shortest_intersection(&self, other: &Self) -> Result<Option<String>, CompareError> {
        self.shortest_intersection_with_options(other, &CompareOptions::default())
    }

    /// Returns a shortest string matched by both patterns, using the given
    /// comparison options.
    ///
    /// See [`shortest_intersection`](Self::shortest_intersection).
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    pub fn shortest_intersection_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<Option<String>, CompareError> {
        let goal = Goal {
            regions: Regions {
                intersection: true,
                ..Regions::default()
            },
            first_only: true,
        };
        Ok(self.search(other, options, goal)?.intersection)
    }

    /// Returns `true` if every string matched by this pattern is matched by
    /// `other`.
    ///
    /// Equal patterns are subsets of each other. Uses the default
    /// [`CompareOptions`]. This is [`shortest_difference`](Self::shortest_difference)
    /// without the example: disproving a subset stops at the first string in
    /// this pattern but not `other`, while proving one explores every pair of
    /// states from which this pattern can still match.
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache. An error does not mean the answer is `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let letters = Pattern::new("[a-z]+")?;
    /// let words = Pattern::new(r"\w+")?;
    /// assert!(letters.is_subset(&words)?);
    /// assert!(!words.is_subset(&letters)?);
    /// assert!(letters.is_subset(&letters)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_subset(&self, other: &Self) -> Result<bool, CompareError> {
        self.is_subset_with_options(other, &CompareOptions::default())
    }

    /// Returns `true` if every string matched by this pattern is matched by
    /// `other`, using the given comparison options.
    ///
    /// See [`is_subset`](Self::is_subset).
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    pub fn is_subset_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<bool, CompareError> {
        Ok(self
            .shortest_difference_with_options(other, options)?
            .is_none())
    }

    /// Returns `true` if every string matched by `other` is matched by this
    /// pattern.
    ///
    /// Equivalent to `other.is_subset(self)`, except that errors identify
    /// this pattern as [`Side::Left`]. Uses the default [`CompareOptions`].
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache. An error does not mean the answer is `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let words = Pattern::new(r"\w+")?;
    /// let letters = Pattern::new("[a-z]+")?;
    /// assert!(words.is_superset(&letters)?);
    /// assert!(!letters.is_superset(&words)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_superset(&self, other: &Self) -> Result<bool, CompareError> {
        self.is_superset_with_options(other, &CompareOptions::default())
    }

    /// Returns `true` if every string matched by `other` is matched by this
    /// pattern, using the given comparison options.
    ///
    /// See [`is_superset`](Self::is_superset).
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    pub fn is_superset_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<bool, CompareError> {
        // Search this pair's right-minus-left region instead of calling
        // `other.is_subset(self)`, so that errors name the correct side.
        let goal = Goal {
            regions: Regions {
                right_minus_left: true,
                ..Regions::default()
            },
            first_only: true,
        };
        Ok(self
            .search(other, options, goal)?
            .right_minus_left
            .is_none())
    }

    /// Returns `true` if no string is matched by both patterns.
    ///
    /// A pattern that matches nothing is disjoint from every pattern. Uses the
    /// default [`CompareOptions`]. This is
    /// [`shortest_intersection`](Self::shortest_intersection) without the
    /// example.
    ///
    /// # Errors
    ///
    /// Returns an error if the state pair limit is exceeded, or if a pattern
    /// compiled to a lazy DFA (see [`DfaKind`]) exhausts
    /// its cache. An error does not mean the answer is `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// use replicant_regex::Pattern;
    ///
    /// let digits = Pattern::new("[0-9]+")?;
    /// assert!(digits.is_disjoint(&Pattern::new("0x[0-9a-f]+")?)?);
    /// assert!(!digits.is_disjoint(&Pattern::new("[0-9]{1,2}")?)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_disjoint(&self, other: &Self) -> Result<bool, CompareError> {
        self.is_disjoint_with_options(other, &CompareOptions::default())
    }

    /// Returns `true` if no string is matched by both patterns, using the given
    /// comparison options.
    ///
    /// See [`is_disjoint`](Self::is_disjoint).
    ///
    /// # Errors
    ///
    /// Returns an error if the configured state pair limit is exceeded, or if a
    /// pattern compiled to a lazy DFA (see [`DfaKind`])
    /// exhausts its cache.
    pub fn is_disjoint_with_options(
        &self,
        other: &Self,
        options: &CompareOptions,
    ) -> Result<bool, CompareError> {
        Ok(self
            .shortest_intersection_with_options(other, options)?
            .is_none())
    }

    /// Runs a search over pairs of states of both patterns' engines.
    fn search(
        &self,
        other: &Self,
        options: &CompareOptions,
        goal: Goal,
    ) -> Result<Found, CompareError> {
        use Engine::{Eager, Lazy};
        let eager = |dfa, start: &StateID| EagerWalk { dfa, start: *start };
        match (&self.engine, &other.engine) {
            (Eager { dfa: l, start: ls }, Eager { dfa: r, start: rs }) => {
                compare::search(eager(l, ls), None, eager(r, rs), None, options, goal)
            }
            (
                Eager { dfa: l, start: ls },
                Lazy {
                    compare: r,
                    cache_limit: rl,
                    ..
                },
            ) => compare::search(eager(l, ls), None, LazyWalk::new(r), *rl, options, goal),
            (
                Lazy {
                    compare: l,
                    cache_limit: ll,
                    ..
                },
                Eager { dfa: r, start: rs },
            ) => compare::search(LazyWalk::new(l), *ll, eager(r, rs), None, options, goal),
            (
                Lazy {
                    compare: l,
                    cache_limit: ll,
                    ..
                },
                Lazy {
                    compare: r,
                    cache_limit: rl,
                    ..
                },
            ) => compare::search(LazyWalk::new(l), *ll, LazyWalk::new(r), *rl, options, goal),
        }
    }
}

/// An error returned when a [`Pattern`] cannot be compiled.
///
/// Returned by [`Pattern::new`] and [`Pattern::with_options`].
#[derive(Debug)]
#[non_exhaustive]
pub enum CompileError {
    /// The expression could not be parsed.
    ///
    /// The string describes the syntax error or unsupported construct.
    Syntax(String),
    /// The nondeterministic finite automaton could not be constructed.
    ///
    /// The string describes the failure, such as exceeding the NFA size limit.
    Nfa(String),
    /// The deterministic finite automaton could not be constructed.
    ///
    /// The string describes the failure, such as an unsupported Unicode word
    /// boundary or an exceeded compilation limit.
    Dfa(String),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "could not parse regex: {error}"),
            Self::Nfa(error) => write!(f, "could not build NFA: {error}"),
            Self::Dfa(error) => write!(f, "could not build DFA: {error}"),
        }
    }
}

impl Error for CompileError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(pattern: &str, accepted: &[&str], rejected: &[&str]) {
        let compiled = Pattern::new(pattern).unwrap();
        for input in accepted {
            assert!(compiled.is_match(input), "{pattern:?} rejected {input:?}");
        }
        for input in rejected {
            assert!(!compiled.is_match(input), "{pattern:?} accepted {input:?}");
        }
    }

    #[test]
    fn requires_the_whole_string() {
        check("ab|ac", &["ab", "ac"], &["", "a", "zab", "acz", "ab\n"]);
        check("^ab$", &["ab"], &["zab", "abz", "ab\n"]);
    }

    #[test]
    fn handles_empty_matches() {
        check("", &[""], &["a", "\n"]);
        check("a*", &["", "a", "aaa"], &["b", "aab"]);
        check("a|", &["", "a"], &["aa", "b"]);
    }

    #[test]
    fn distinguishes_nul_bytes_from_end_of_input() {
        check(r"a\x00", &["a\0"], &["a", "a\0b", "a\0\0"]);
    }

    #[test]
    fn handles_repetition_and_alternation() {
        check("(ab|ac)*", &["", "ab", "acab"], &["a", "abc", "abb"]);
        check("a(b|c)*", &["a", "ab", "acbc"], &["", "aba", "b"]);
        check("[a-c]{2,3}", &["ab", "ccc"], &["a", "abcd", "dddd"]);
        check("a|ab", &["a", "ab"], &["", "abc"]);
        check("a*?", &["", "a", "aaa"], &["b", "aab"]);
    }

    #[test]
    fn preserves_flags_without_weakening_whole_string_matching() {
        check("(?i)ab", &["ab", "AB", "aB"], &["xab", "ABx"]);
        check("(?m)^a$", &["a"], &["a\n", "\na", "b\na\nc"]);
        check("(?s:.)", &["a", "\n", "é"], &["", "ab"]);
    }

    #[test]
    fn trailing_extended_mode_comments_cannot_hide_anchors() {
        check("(?x)a # comment", &["a"], &["", "ab", "ba"]);
        check("(?x)# only a comment", &[""], &["a"]);
    }

    #[test]
    fn matches_unicode_without_normalization() {
        check("é|猫", &["é", "猫"], &["e\u{301}", "猫猫", "xé"]);
        check(r"\p{Greek}+", &["α", "Ωβ"], &["", "abc", "αx"]);
        check(".", &["é", "🦉"], &["", "\n", "ab"]);
    }

    #[test]
    fn accepts_ascii_word_boundaries() {
        check(r"(?-u:\b)[a-z]+(?-u:\b)", &["cat"], &["", " cat", "cat!"]);
    }

    #[test]
    fn rejects_invalid_and_unsupported_patterns() {
        for pattern in ["[", "(", r"(a)\1", "a(?=b)", "(?<=a)b", r"(?-u:.)"] {
            let error = Pattern::new(pattern).unwrap_err();
            assert!(
                matches!(error, CompileError::Syntax(_)),
                "{pattern}: {error}"
            );
            assert!(error.to_string().contains("could not parse regex"));
        }
    }

    #[test]
    fn rejects_unicode_word_boundaries_instead_of_approximating_them() {
        let error = Pattern::new(r"\bcat\b").unwrap_err();
        assert!(matches!(error, CompileError::Dfa(_)));
        assert!(error.to_string().contains("Unicode word"));
    }

    #[test]
    fn default_options_preserve_matching() {
        let options = CompileOptions::default();
        assert_eq!(options.get_nfa_size_limit(), Some(10 * 1024 * 1024));
        assert_eq!(options.get_dfa_size_limit(), Some(10 * 1024 * 1024));
        assert_eq!(options.get_determinize_size_limit(), Some(10 * 1024 * 1024));
        assert_eq!(options.get_dfa_kind(), DfaKind::Full);
        assert_eq!(CompileOptions::new(), options);
        let default = Pattern::new("a(b|c)*").unwrap();
        let explicit = Pattern::with_options("a(b|c)*", &options).unwrap();
        for input in ["", "a", "abc", "acbc", "aba"] {
            assert_eq!(default.is_match(input), explicit.is_match(input));
        }
    }

    #[test]
    fn compilation_limits_can_be_disabled() {
        let pattern = Pattern::with_options("ab|ac", &no_limits()).unwrap();
        assert!(pattern.is_match("ab"));
        assert!(!pattern.is_match("abc"));
    }

    fn no_limits() -> CompileOptions {
        CompileOptions::new()
            .nfa_size_limit(None)
            .dfa_size_limit(None)
            .determinize_size_limit(None)
            .dfa_kind(DfaKind::Full)
    }

    fn with_fallback() -> CompileOptions {
        CompileOptions::new().dfa_kind(DfaKind::Auto)
    }

    #[test]
    fn each_compilation_limit_is_enforced_independently() {
        for stage in 0..3 {
            let mut options = no_limits();
            match stage {
                0 => options = options.nfa_size_limit(Some(0)),
                1 => options = options.dfa_size_limit(Some(0)),
                _ => options = options.determinize_size_limit(Some(0)),
            }
            let error = Pattern::with_options("ab|ac", &options).unwrap_err();
            if stage == 0 {
                assert!(matches!(error, CompileError::Nfa(_)), "{error}");
            } else {
                assert!(matches!(error, CompileError::Dfa(_)), "{error}");
            }
            assert!(error.to_string().contains("limit"), "{error}");
        }
    }

    #[test]
    fn fallback_cannot_bypass_nfa_or_zero_dfa_limits() {
        for nfa_limit in [true, false] {
            let mut options = no_limits().dfa_kind(DfaKind::Auto);
            if nfa_limit {
                options = options.nfa_size_limit(Some(0));
            } else {
                // A zero DFA limit also leaves no room for a lazy DFA's cache.
                options = options.dfa_size_limit(Some(0));
            }
            let error = Pattern::with_options("ab|ac", &options).unwrap_err();
            if nfa_limit {
                assert!(matches!(error, CompileError::Nfa(_)), "{error}");
            } else {
                assert!(matches!(error, CompileError::Dfa(_)), "{error}");
            }
            assert!(error.to_string().contains("limit"), "{error}");
        }
    }

    #[test]
    fn fallback_is_off_by_default() {
        assert_eq!(CompileOptions::default().get_dfa_kind(), DfaKind::Full);
        let error = Pattern::new("(a|b)*a(a|b){20}").unwrap_err();
        assert!(matches!(error, CompileError::Dfa(_)), "{error}");
        assert!(error.to_string().contains("limit"), "{error}");
    }

    #[test]
    fn lazy_kind_skips_the_full_dfa() {
        let lazy = CompileOptions::new().dfa_kind(DfaKind::Lazy);
        let pattern = Pattern::with_options("ab|ac", &lazy).unwrap();
        assert!(pattern.is_lazy());
        assert!(pattern.is_match("ab"));
        assert!(!pattern.is_match("abc"));
        // The determinization limit only applies to full DFAs.
        let unlimited = lazy.clone().determinize_size_limit(Some(0));
        assert!(
            Pattern::with_options("ab|ac", &unlimited)
                .unwrap()
                .is_lazy()
        );
        // A pattern whose full DFA has about 2^21 states compiles directly.
        let large = Pattern::with_options("(a|b)*a(a|b){20}", &lazy).unwrap();
        assert!(large.is_lazy());
        assert!(large.is_match(&format!("a{}", "b".repeat(20))));
    }

    #[test]
    fn lazy_kind_still_enforces_limits_and_features() {
        let lazy = CompileOptions::new().dfa_kind(DfaKind::Lazy);
        let error =
            Pattern::with_options("ab|ac", &lazy.clone().nfa_size_limit(Some(0))).unwrap_err();
        assert!(matches!(error, CompileError::Nfa(_)), "{error}");
        // A zero DFA size limit leaves no room for the cache.
        let error =
            Pattern::with_options("ab|ac", &lazy.clone().dfa_size_limit(Some(0))).unwrap_err();
        assert!(matches!(error, CompileError::Dfa(_)), "{error}");
        let error = Pattern::with_options(r"\bcat\b", &lazy).unwrap_err();
        assert!(matches!(error, CompileError::Dfa(_)), "{error}");
        assert!(error.to_string().contains("Unicode word"), "{error}");
    }

    #[test]
    fn small_patterns_use_a_full_dfa() {
        let options = with_fallback();
        assert!(!Pattern::new("a(b|c)*").unwrap().is_lazy());
        assert!(
            !Pattern::with_options("a(b|c)*", &options)
                .unwrap()
                .is_lazy()
        );
        assert!(
            !Pattern::with_options(r"\w{30}", &options)
                .unwrap()
                .is_lazy()
        );
    }

    #[test]
    fn exceeding_a_dfa_size_limit_falls_back_to_a_lazy_dfa() {
        // The full DFA for this pattern has about 2^21 states.
        let pattern = Pattern::with_options("(a|b)*a(a|b){20}", &with_fallback()).unwrap();
        assert!(pattern.is_lazy());
        let accepted = format!("a{}", "b".repeat(20));
        for input in [accepted.clone(), format!("bb{accepted}")] {
            assert!(pattern.is_match(&input), "{input:?}");
        }
        for input in ["", "a", &"b".repeat(21), &format!("{accepted}b"), "c"] {
            assert!(!pattern.is_match(input), "{input:?}");
        }

        // Exceeding only the determinization limit also falls back.
        let options = no_limits()
            .determinize_size_limit(Some(0))
            .dfa_kind(DfaKind::Auto);
        let pattern = Pattern::with_options("ab|ac", &options).unwrap();
        assert!(pattern.is_lazy());
        assert!(pattern.is_match("ab"));
        assert!(!pattern.is_match("abc"));
    }

    #[test]
    fn lazy_matching_survives_cache_clears() {
        // A small cache must be cleared repeatedly while matching long inputs.
        let options = with_fallback().dfa_size_limit(Some(256 * 1024));
        let pattern = Pattern::with_options("(a|b)*a(a|b){20}", &options).unwrap();
        assert!(pattern.is_lazy());
        // A pseudo-random input reaches tens of thousands of distinct states:
        // each one records which of the last 21 characters were `a`.
        let mut seed = 0x2545_f491_u32;
        let mut input: String = (0..40_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                if seed & 1 == 0 { 'a' } else { 'b' }
            })
            .collect();
        for last in ['a', 'b'] {
            input.replace_range(input.len() - 21..input.len() - 20, &last.to_string());
            assert_eq!(pattern.is_match(&input), last == 'a');
        }
        input.push('c');
        assert!(!pattern.is_match(&input));
    }

    #[test]
    fn unsupported_features_do_not_fall_back() {
        let options = no_limits()
            .determinize_size_limit(Some(0))
            .dfa_kind(DfaKind::Auto);
        let error = Pattern::with_options(r"\bcat\b", &options).unwrap_err();
        assert!(error.to_string().contains("Unicode word"), "{error}");
    }

    #[test]
    fn syntax_diagnostics_preserve_pattern_and_reason() {
        let error = Pattern::new("[abc").unwrap_err();
        let CompileError::Syntax(details) = &error else {
            panic!("expected syntax error: {error}");
        };
        assert!(details.contains("[abc"), "{details}");
        assert!(details.contains("unclosed character class"), "{details}");
        assert!(error.source().is_none());
    }
}
