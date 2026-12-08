# Changelog

All notable changes to the `replicant-regex` library are documented here. The
`vk` command-line tool has its own changelog in
[`cli/CHANGELOG.md`](cli/CHANGELOG.md).

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-08

### Breaking changes

- `CompileOptions` and `CompareOptions` have private fields. Construct them
  with `new()` (or `default()`), configure them with chained setters, and read
  them with `get_*` methods. Adding options is no longer a breaking change.

  ```rust
  // 0.1
  let options = CompileOptions {
      dfa_size_limit: Some(64 << 20),
      ..CompileOptions::default()
  };
  let limit = options.dfa_size_limit;

  // 0.2
  let options = CompileOptions::new().dfa_size_limit(Some(64 << 20));
  let limit = options.get_dfa_size_limit();
  ```

- The `cli` feature is removed, and this package no longer contains the `vk`
  binary. The library depends only on `regex-automata` and `regex-syntax`.
  `default-features = false` is no longer needed and can be dropped; enabling
  `features = ["cli"]` is now an error. Install the CLI with
  `cargo install replicant-cli`.

### Added

- Containment and disjointness:
  - `Pattern::relate` returns a `Relation` with a shortest example of each
    region: `left_minus_right`, `right_minus_left`, and `intersection`.
  - `Relation::containment` summarizes inclusion as a `Containment`: `Equal`,
    `Subset`, `Superset`, or `Incomparable`. `Relation::is_disjoint` reports
    whether the patterns share a string.
  - Single-property methods that stop at the first example they need:
    `shortest_difference`, `shortest_intersection`, `is_subset`, `is_superset`,
    and `is_disjoint`, each with a `_with_options` variant.
- Lazy DFAs for patterns whose full DFA is too large:
  - `DfaKind`, set with `CompileOptions::dfa_kind`, chooses between `Full` (the
    default, unchanged from 0.1), `Auto` (a full DFA, falling back to a lazy one
    when it exceeds a size limit), and `Lazy`.
  - `Pattern::is_lazy` reports which kind a pattern was compiled to.
  - `CompareError::CacheLimitExceeded { side, limit }` reports a lazy DFA cache
    that ran out of space.
- Crate-level documentation covering the comparison methods, matching
  semantics, unsupported syntax, counterexample order, and resource limits,
  with runnable examples.

### Changed

- Among equally short counterexamples, the most readable is returned:
  lowercase letters first, then uppercase letters, digits, space, other
  printable ASCII, non-ASCII text, `\t`, `\n`, `\r`, and other control
  characters last. For example, `.` vs `[a-z]` now gives `"A"` instead of
  `"\0"`. Counterexamples are still shortest, but may differ from 0.1.
- The minimum supported dependency versions are raised to `regex-automata`
  0.4.19 and `regex-syntax` 0.8.12.

## [0.1.1] - 2026-10-14

### Added

- The `vk` binary has configurable resource limits and JSON output.
- The CLI dependencies are optional, behind the default `cli` feature.

## [0.1.0] - 2026-10-14

### Added

- `Pattern` checks whether two regular expressions are equivalent under
  whole-string matching and finds a shortest counterexample when they are not.
- The `vk` command-line tool.

[0.2.0]: https://github.com/nextonesfaster/replicant/compare/v0.1.1...replicant-regex-v0.2.0
[0.1.1]: https://github.com/nextonesfaster/replicant/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/nextonesfaster/replicant/releases/tag/v0.1.0
