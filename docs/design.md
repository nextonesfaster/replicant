# Design

Replicant provides a Rust library and the `vk` command for regex equivalence
checking and shortest counterexamples. This document describes the matching
semantics and implementation.

The repository is a Cargo workspace. The `replicant-regex` package at the root
is the library and depends only on `regex-automata` and `regex-syntax`. The
`replicant-cli` package in `cli/` builds `vk`, owns the argument-parsing and
serialization dependencies (`clap`, `serde`, `serde_json`), and holds the CLI
integration tests. The `replicant-wasm` package in `wasm/` wraps the library for
the web interface in `web/`; it is not published. `scripts/check` fails if the
library gains a dependency on any of the CLI's crates or on `wasm-bindgen`.

The two packages are versioned independently, because their public interfaces
differ. The library's is its Rust API; the CLI's is its flags, output, JSON
fields, and exit codes. A breaking change to one is not a breaking change to the
other, and a release of one does not require a release of the other. The CLI
depends on the library through a normal version requirement, raised when it
starts using newer library features. Releases are tagged per package, such as
`replicant-regex-v0.2.0` and `replicant-cli-v0.2.0`. When a CLI release needs an
unreleased library version, publish the library first.

## Matching semantics

- **Whole-string matching.** Each expression must accept the entire input.
  Explicit anchors are optional: `a` and `^a$` describe the same language.
  An expression matching a substring does not make the entire input a match.
- **UTF-8 strings.** The comparison domain is all valid UTF-8 strings, including
  the empty string. Unicode normalization is not performed: composed and
  decomposed spellings are distinct inputs.
- **Rust regex syntax, with a documented subset.** The implementation will use
  `regex-automata`. The initial scope includes literals, character classes,
  concatenation, alternation, grouping, repetition, anchors, Unicode character
  classes, and flags supported by its DFA engine. Backreferences, lookaround,
  Unicode word boundaries, and expressions that can match invalid UTF-8 are
  unsupported and must produce errors. ASCII word boundaries may be used with
  Unicode mode disabled for those assertions, such as `(?-u:\b)`.
- **Shortest counterexamples.** A counterexample must be accepted by exactly one
  expression. Shortest means fewest UTF-8 bytes, not fewest Unicode characters
  or grapheme clusters. Ties are broken toward readable witnesses (see below),
  so equally short inputs prefer letters over control bytes. Output must
  escape control characters and make the empty string visible as `""`.
- **Exact answers or explicit errors.** Equivalence must be proved by exhausting
  the reachable search space. Invalid syntax, unsupported constructs, and
  resource exhaustion are errors, never evidence of equivalence.
- **Bounded resources.** DFA construction and the number of visited state pairs
  will have finite limits. Hitting a limit must report that the comparison could
  not be completed.

Compilation defaults to a 10 MiB limit for each of the NFA, DFA, and auxiliary
determinization storage. Callers can change these independently through
`CompileOptions` and `Pattern::with_options`. `Some(bytes)` sets a limit; `None`
disables it. These are separate limits, not a cap on total process memory.

`CompileOptions` and `CompareOptions` have private fields. Options are set with
chained methods that take and return the configuration
(`CompileOptions::new().dfa_size_limit(Some(n)).dfa_kind(DfaKind::Auto)`) and read
with `get_*` methods. This follows the `Config` types in `regex-automata` and
the Rust API Guidelines (private fields, C-STRUCT-PRIVATE; builders,
C-BUILDER), so new options can be added in a compatible release. Public fields
would make every new option a breaking change, and `#[non_exhaustive]` would
prevent callers from writing struct literals at all, even with
`..Default::default()`.

### DFA kinds and the lazy fallback

`CompileOptions::dfa_kind` selects one of three `DfaKind`s:

- `Full` (the library default) builds a full (eager) DFA. Exceeding the DFA or
  determinization limit is a compile error.
- `Auto` builds a full DFA first. If construction fails because the DFA or
  determinization limit is exceeded, the pattern falls back to a lazy DFA
  (`regex_automata::hybrid`) that builds states on demand. Other build errors,
  such as unsupported Unicode word boundaries, are reported without a fallback.
  If the lazy DFA cannot be built either (its minimum cache size exceeds the
  limit), the full DFA's error is reported.
- `Lazy` builds only the lazy DFA, skipping the full build. Build errors from
  the lazy DFA are reported directly.

The lazy DFA's cache is bounded by the DFA size limit; `None` leaves it
unbounded. The determinization limit applies only to the full DFA, so under
`Auto` exceeding it alone always triggers the fallback, and under `Lazy` it is
unused.

The comparison stores state IDs for every discovered pair, so the lazy DFA used
for comparison is configured to give up rather than clear its cache, which would
invalidate those IDs. Running out of cache returns
`CompareError::CacheLimitExceeded`, naming the pattern and its limit.
`Pattern::is_match` uses a second lazy DFA over the same NFA that may clear its
cache, because matching holds only the current state; it remains infallible.

A lazy DFA helps when the patterns differ on a short input: the search stops
after visiting only the states needed to reach it. It does not help when proving
equivalence or finding a long counterexample, which visit most reachable states
anyway. Lazy states also use more memory than eager ones, so a pattern that
narrowly fits the eager limit can exhaust a lazy cache of the same size. `Auto`
therefore always attempts the full DFA first, and its results are never worse
than `Full`'s. Each fallback costs one failed eager build, bounded by the
compilation limits.

That cost is what `Lazy` avoids. Measured with release builds, comparing `x`
against `(a|b)*a(a|b){20}` (about 2^21 full DFA states) takes 0.06 s under
`Auto` at the default limits and 0.008 s under `Lazy`. With both limits raised
to 1 GiB, `Auto` spends 1.3 s and 417 MB on the failed full build, while `Lazy`
needs a few megabytes. In exchange, `Lazy` can fail where a full DFA succeeds:
`(?i)\w{60}` and `\w{60}` are proven equivalent with full DFAs but exhaust a
10 MiB lazy cache.

`DfaKind` replaces a boolean fallback flag because there are three real
choices. It is `#[non_exhaustive]` so that further kinds can be added.

Lazy DFAs are opt-in for the library and `auto` is the default in the CLI,
because they change behaviour that library callers may depend on:

- Oversized patterns no longer fail at compilation, so callers that use the
  limits to reject expensive input up front would silently stop doing so.
  Failures move to comparison as `CompareError::CacheLimitExceeded`.
- The determinization limit stops being a hard limit on its own.
- `Pattern::is_match` on a lazy pattern is far slower than on a full DFA.
  `Pattern::is_lazy` reports which engine was built.

The CLI is run by a person who wants an answer and sees the result, so it
defaults to `--dfa auto` and offers `--dfa full` and `--dfa lazy`.

`CompileError` distinguishes syntax, NFA construction, and DFA construction
failures. Each variant holds a diagnostic string; dependency error types are not
exposed. Diagnostic wording is not a stable interface.

`Pattern::is_equivalent` returns whether two compiled patterns match exactly the
same UTF-8 strings. It searches pairs of DFA states in breadth-first order,
checking acceptance at end of input at each pair. Invalid UTF-8 cannot be
accepted by either compiled pattern and therefore cannot distinguish them.

Comparison defaults to a limit of 100,000 distinct state pairs, including the
initial pair. `CompareOptions::state_pair_limit` changes or disables this limit
through `Pattern::is_equivalent_with_options` or `Pattern::compare_with_options`.
Exceeding it returns
`CompareError::StateLimitExceeded`; exhausting a lazy DFA cache returns
`CompareError::CacheLimitExceeded`. Equivalence is reported only after all
reachable pairs have been explored; finding different acceptance reports
inequivalence.

`Pattern::compare` returns `Comparison::Equivalent` or
`Comparison::Different(Counterexample)`. A counterexample contains a UTF-8 input
and the `Side` that accepts it: `Left` is the method receiver, and `Right` is the
other pattern. The search stores a predecessor and byte for each discovered
state pair. Following these links reconstructs a shortest distinguishing string
in bytes, including the empty string when it distinguishes the patterns.

Successors are expanded in a fixed byte order rather than numerically:
lowercase ASCII letters, uppercase letters, digits, space, other printable
ASCII, non-ASCII bytes (`0x80`–`0xFF`), then `\t`, `\n`, `\r`, and finally the
remaining control bytes and DEL. Within each group, bytes keep numeric order.
Because BFS reaches each state pair first along the smallest path under this
order, the returned witness is the lexicographically smallest of all shortest
witnesses under it. Length is still the primary criterion: `vk '.' '[a-z]'`
reports `"A"`, and a one-byte control character still beats any two-byte
input. Ordering applies to bytes, so among non-ASCII characters it follows
UTF-8 encoding order rather than any notion of familiarity.

`Pattern::is_equivalent` delegates to the same search and returns only the
equivalence decision.

### Relations

Each reachable state pair belongs to one region of the two languages' Venn
diagram, according to which DFAs accept at end of input: left minus right,
right minus left, the intersection, or neither. The search is parameterized by
the regions to find and whether to stop at the first example. By the BFS
argument above, the first pair found in each region yields its smallest
shortest example.

- `compare` searches for both differences and stops at the first example.
- `relate` searches for all three regions and stops when it has found them all
  or explored every reachable pair. It returns a `Relation` with one example
  per region in `left_minus_right`, `right_minus_left`, and `intersection`,
  each `None` when the region is empty.
- `shortest_difference` and `shortest_intersection` each search for one region
  and stop at its first example. These back the CLI's `--subset` and
  `--disjoint`.
- `is_subset`, `is_superset`, and `is_disjoint` run the same single-region
  searches and return only whether the region is empty, as `is_equivalent`
  does for `compare`. `is_superset` searches the right-minus-left region of
  the receiver and argument rather than swapping them, so errors still name
  the correct side.

Names follow the set vocabulary used by Rust's `HashSet` (`difference`,
`intersection`, `is_subset`, `is_superset`, `is_disjoint`) and by automata
libraries. "A minus B" is the usual reading of A ∖ B (dk.brics.automaton calls
the operation `minus`). Example-returning methods are prefixed with `shortest`,
as in dk.brics.automaton's `getShortestExample`, because in those libraries and
in `std`, bare `difference` and `intersection` produce a whole set or
automaton. Such operations, which would return a new language with methods
like `shortest_example` and `is_empty`, may be added later as a separate API
rather than on `Pattern`.

`Relation` stores the facts; properties are derived from them. Containment and
disjointness are separate because they are independent: a pattern that matches
nothing is both a subset of and disjoint from every pattern, so no single label
could describe it. `Relation::containment` returns a `Containment` (`Equal`,
`Subset`, `Superset`, or `Incomparable`), determined only by the left-minus-right
and right-minus-left regions. Exactly one variant always holds, so the enum is not
`#[non_exhaustive]`. `Relation::is_disjoint` is determined only by the "intersection"
region.

A pair is not expanded when it cannot lead to a region still being searched
for: strings in the left minus the right need the left DFA to be alive, strings
in the right minus the left need the right DFA, and strings in the intersection
need both. A dead state stays dead, so the
pair's successors are no more useful. This lets `shortest_difference` prove
`abc` a subset of a pattern with thousands of states after visiting a handful
of pairs. `relate` benefits less, because it searches for every region at once.
The test for deadness is conservative, so skipping only saves work and never
changes a result.

When a limit is exceeded, no partial result is returned, even if some regions
were already found. Library inputs and counterexamples are ordinary strings;
escaping them for terminal output belongs to the CLI.

The CLI accepts two patterns and defaults to the library's compilation and
comparison limits. `--nfa-limit`, `--dfa-limit`, and
`--determinize-limit` override the compilation limits for both patterns;
`--state-limit` overrides the comparison limit. Sizes accept integer byte
counts or case-sensitive decimal/binary unit suffixes. State pair limits accept integer counts.
`none` disables a limit; zero remains a zero limit.

The CLI prints quoted counterexamples with control characters,
quotes, and backslashes escaped. Printable Unicode is preserved, and an empty
counterexample is printed as `""`. Results go to stdout and errors to stderr.
`--help` and `--version` exit successfully without comparing patterns. Patterns
beginning with a hyphen must follow `--`.

The CLI uses these exit codes:

| Code | Meaning |
| --- | --- |
| `0` | The patterns recognize the same language, or the property checked by `--subset` or `--disjoint` holds. |
| `1` | The patterns differ, or the checked property does not hold; output includes a witness. |
| `2` | Invalid arguments or comparison failure. |

`--relation`, `--subset`, and `--disjoint` select the relation search and the
single-region checks described above; at most one may be given. Without them,
the CLI compares for equivalence as before.

`--json` emits one JSON object with `equivalent`, `counterexample`, and `matches`
fields, followed by a newline. Equivalent patterns have `null` counterexample
and matching-side fields. Different patterns have a string counterexample and
`"left"` or `"right"`. The empty string is a valid counterexample. Field order is
not part of the output contract. Errors still go to stderr as plain text, with
no comparison object on stdout, and exit codes are unchanged. `--relation`
replaces those fields with `containment`, `disjoint`, `left_minus_right`, `right_minus_left`,
and `intersection`. `--subset` and `--disjoint` use `holds` and
`counterexample`.

A passing `--subset` also reports a shortest string in the right minus the
left, so that widening a pattern shows what it added (`none` if the patterns
are equal). The library has no method that finds this region relative to the
receiver and stops early, so the CLI calls `shortest_difference` with the
patterns swapped, and swaps the side named in a `CacheLimitExceeded` error
back. This search runs after the subset is proven, so if it exceeds a limit
the result is still reported as a subset with exit status 0, and the addition
is reported as unknown (`right_minus_left_error` in JSON). A failing check does
not run it.

## Web interface

The web interface in `web/` runs the library in the browser as WebAssembly, so
it needs no server and patterns never leave the page. GitHub Pages hosts the
static build (`.github/workflows/pages.yml`).

- **Bindings.** `replicant-wasm` exposes a `Session` that compiles both
  patterns once, reports each pattern's compilation result and whether it
  matches a test string, and runs one comparison mode. Requests and results
  cross the boundary as JSON strings shaped like the CLI's `--json` output, so
  the crate's logic is plain Rust that is tested natively. A passing subset
  check reports what the right pattern adds, as the CLI does: a second search
  with the patterns swapped, whose errors have their side swapped back and do
  not undo the proven subset.
- **Worker.** Comparisons run in a Web Worker so the page stays responsive. The
  library has no cancellation, so the page cancels a comparison by terminating
  the worker and starting another. The page compiles the WebAssembly module
  once and sends it to each new worker, so a restart only instantiates it.
- **Reuse.** The worker keeps the last session and outcome. A change to only the
  test string reuses both, and does not cancel a running comparison: the page
  queues it until the comparison finishes. Any other change cancels the
  running comparison.
- **Limits.** The interface shows the library's default limits, read from the
  bindings rather than duplicated. WebAssembly here is 32-bit, so limits are at
  most `u32::MAX` (4 GiB for sizes); the page rejects larger values.
- **Size.** The `wasm-release` profile optimizes for size (`opt-level = "s"`,
  LTO, one codegen unit, `panic = "abort"`). The module is about 980 KB, 290 KB
  gzipped, mostly Unicode tables needed by `\w`, `\d`, and case-insensitive
  matching.
- **Sharing.** The page keeps its state in the URL fragment, writing only values
  that differ from the defaults, so a link reproduces a comparison.
- **Theme.** Colours are declared once with CSS `light-dark()`, so the page
  follows the system setting by default. A menu button (monitor, sun, or moon
  icon for the current choice) offers System, Light, and Dark; it sets
  `color-scheme` through a `data-theme` attribute and saves the choice in
  `localStorage`. The menu follows the WAI-ARIA menu button pattern (arrow keys,
  Home, End, Escape returning focus to the button). The theme is
  a viewer preference, so it is not part of shared links. An inline script in `index.html` applies the saved theme
  before the first paint, avoiding a flash of the wrong theme.

## Testing

Unit and integration tests check specific behaviour. Three broader checks
guard correctness:

- **Finite-language oracle** (`tests/comparison.rs`). About 90 patterns without
  repetition are built alongside their exact languages. For every ordered
  pair, each method must return exactly the shortest, most readable example
  computed from set operations, on eager and lazy engines.
- **Differential tests** (`tests/differential.rs`). Random pairs of patterns
  over the alphabet {a, b} use repetition, alternation, empty and never-matching
  expressions, `^`, `$`, and ASCII word boundaries. Pairs are mixed so that
  every containment and disjointness combination occurs. Because the patterns
  only match strings of `a` and `b`, enumerating all such strings up to length
  8 is an exact oracle up to that length. Membership comes from the `regex`
  crate, whose matching engines are independent of the DFAs built here. Every
  `is_match` result and every method's result is checked against it, on eager,
  lazy, and mixed engines. Examples longer than 8 bytes are checked for
  membership in their region. Both crates use `regex-syntax`, so parsing is not
  independently tested.
- **Mutation checks.** Changes to the search, the readable ordering, pruning,
  acceptance at end of input, and engine-specific matching were made
  deliberately during development, and the tests above caught them. Removing
  the end anchor added during compilation is not caught, because matching and
  comparison only check acceptance at end of input; the anchor does not change
  any result.

## Approach

Compile each expression into a deterministic finite automaton (DFA), enforcing
whole-string matching. Search pairs of states in breadth-first order. A pair
where exactly one automaton accepts at end of input identifies a counterexample;
predecessor links reconstruct a shortest witness. Exhausting all reachable pairs
proves equivalence. This explores the symmetric difference of the languages
without generating random test strings.

## Incremental implementation

1. Define the package name and initial contract (this scaffold).
2. Compile a single expression into a DFA with whole-string semantics.
3. Decide equivalence by traversing reachable state pairs.
4. Reconstruct a shortest counterexample and identify the accepting pattern.
5. Enforce compilation and search limits with explicit errors.
6. Add the CLI, escaped output, help, and exit codes.
7. Cross-check small cases against an independent matcher and document usage.

DFA minimization, additional regex dialects, visualizations, and performance
tuning are deferred until the core comparison works.

