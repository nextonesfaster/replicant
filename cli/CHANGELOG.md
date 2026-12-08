# Changelog

All notable changes to `replicant-cli`, the `vk` command-line tool, are
documented here. The library has its own changelog in
[`CHANGELOG.md`](../CHANGELOG.md).

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-08

This is the first release of `vk` as its own package. Versions 0.1.0 and 0.1.1
were part of `replicant-regex`; this release continues their numbering.

### Breaking changes

- Install `vk` with `cargo install replicant-cli`. `cargo install
  replicant-regex` no longer installs it. Uninstall the old package first with
  `cargo uninstall replicant-regex`, since both provide a `vk` binary.

### Added

- `--relation` reports how the patterns relate: their containment (`equal`,
  `subset`, `superset`, or `incomparable`), whether they are disjoint, and a
  shortest example of the left minus the right, the right minus the left, and
  the intersection.
- `--subset` and `--disjoint` check one property and stop at the first
  counterexample. Exit status is 0 if the property holds and 1 if not.
- A passing `--subset` also reports a shortest string matched by RIGHT but not
  LEFT, which shows what widening a pattern added, or `none` if the patterns
  are equal. If that search exceeds a limit, the subset still holds and the
  addition is reported as unknown.
- `--json` covers the new modes. Default comparison output is unchanged.
- `--dfa full|auto|lazy` chooses the kind of DFA patterns are compiled to.

### Changed

- By default (`--dfa auto`), a pattern whose full DFA exceeds the DFA or
  determinization limit falls back to a lazy DFA instead of failing. Its cache
  is bounded by `--dfa-limit`. Use `--dfa full` for the previous behavior.
- Among equally short counterexamples, the most readable is reported, for
  example `"A"` rather than `"\0"` for `vk '.' '[a-z]'`. Counterexamples are
  still shortest, but may differ from 0.1.

[0.2.0]: https://github.com/nextonesfaster/replicant/compare/v0.1.1...replicant-cli-v0.2.0
