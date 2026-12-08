# Design

Replicant provides a Rust library and the `vk` command for regex equivalence
checking and shortest counterexamples. This document describes the matching
semantics and implementation.

The default `cli` Cargo feature enables the `vk` binary and its argument-parsing
and serialization dependencies. The library API does not require this feature.
Library consumers can use `default-features = false` to exclude `clap`, `serde`,
and `serde_json`. CLI integration tests require `cli`; library tests run in both
configurations.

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
determinization storage. Callers can change these independently through `CompileOptions`
and `Pattern::with_options`. `Some(bytes)` sets a limit; `None` disables it.
These are separate limits, not a cap on total process memory.

### Lazy DFA fallback

A pattern is first compiled to a full (eager) DFA. If construction fails because
the DFA or determinization limit is exceeded and `CompileOptions::lazy_fallback`
is set, the pattern falls back to a lazy DFA (`regex_automata::hybrid`) that
builds states on demand. Other build errors,
such as unsupported Unicode word boundaries, are reported without a fallback. If
the lazy DFA cannot be built either (its minimum cache size exceeds the limit),
the original error is reported.

The lazy DFA's cache is bounded by `dfa_size_limit`; `None` leaves it unbounded.
The determinization limit applies only to the full DFA, so exceeding it alone
always triggers the fallback.

The comparison stores state IDs for every discovered pair, so the lazy DFA used
for comparison is configured to give up rather than clear its cache, which would
invalidate those IDs. Running out of cache returns
`CompareError::CacheLimitExceeded`, naming the pattern and its limit.
`Pattern::is_match` uses a second lazy DFA over the same NFA that may clear its
cache, because matching holds only the current state; it remains infallible.

The fallback helps when the patterns differ on a short input: the search stops
after visiting only the states needed to reach it. It does not help when proving
equivalence or finding a long counterexample, which visit most reachable states
anyway. Lazy states also use more memory than eager ones, so a pattern that
narrowly fits the eager limit can exhaust a lazy cache of the same size. Eager
compilation is therefore always attempted first, and results are never worse
than without the fallback. The fallback costs one failed eager build, bounded by
the compilation limits.

The fallback is opt-in for the library and on by default in the CLI, because it
changes behaviour that library callers may depend on:

- Oversized patterns no longer fail at compilation, so callers that use the
  limits to reject expensive input up front would silently stop doing so.
  Failures move to comparison as `CompareError::CacheLimitExceeded`.
- `determinize_size_limit` stops being a hard limit on its own.
- `Pattern::is_match` on a lazy pattern is far slower than on a full DFA.
  `Pattern::is_lazy` reports which engine was built.

The CLI is run by a person who wants an answer and sees the result, so it
enables the fallback and offers `--no-lazy-fallback` to turn it off.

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
equivalence decision. Library inputs and counterexamples are ordinary strings;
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
| `0` | The patterns recognize the same language. |
| `1` | The patterns differ; output includes a witness and which pattern accepts it. |
| `2` | Invalid arguments or comparison failure. |

`--json` emits one JSON object with `equivalent`, `counterexample`, and `matches`
fields, followed by a newline. Equivalent patterns have `null` counterexample
and matching-side fields. Different patterns have a string counterexample and
`"left"` or `"right"`. The empty string is a valid counterexample. Field order is
not part of the output contract. Errors still go to stderr as plain text, with
no comparison object on stdout, and exit codes are unchanged.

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

