# Replicant

[![CI](https://github.com/nextonesfaster/replicant/actions/workflows/ci.yml/badge.svg)](https://github.com/nextonesfaster/replicant/actions/workflows/ci.yml)
[![replicant-regex on crates.io](https://img.shields.io/crates/v/replicant-regex.svg?label=replicant-regex)](https://crates.io/crates/replicant-regex)
[![replicant-cli on crates.io](https://img.shields.io/crates/v/replicant-cli.svg?label=replicant-cli)](https://crates.io/crates/replicant-cli)
[![docs.rs](https://docs.rs/replicant-regex/badge.svg)](https://docs.rs/replicant-regex)
[![License](https://img.shields.io/crates/l/replicant-regex.svg)](#license)

Replicant checks whether two regular expressions match exactly the same strings.
When they differ, it finds a shortest counterexample. It can also tell whether
one pattern matches a subset of the other's strings, whether the two share any
string, and show a shortest example of each difference. Answers are exact: they
come from the patterns' automata, not from sampling inputs.

Replicant is available as:

- **A web interface** at
  [nextonesfaster.github.io/replicant](https://nextonesfaster.github.io/replicant/).
  It runs in your browser; patterns are never sent anywhere.
- **A command-line tool, `vk`,** in the
  [`replicant-cli`](https://crates.io/crates/replicant-cli) package. Install it
  with `cargo install --locked replicant-cli`; see [Usage](#usage).
- **A Rust library,
  [`replicant-regex`](https://crates.io/crates/replicant-regex),** with no CLI
  dependencies. See [Library](#library) and the
  [API documentation](https://docs.rs/replicant-regex).

## Usage

```sh
$ vk 'ab|ac' 'a(b|c)'
equivalent

$ vk 'a(b|c)' 'a(b|c)*'
different
counterexample: "a"
matches: right
```

Patterns match the entire input. Counterexamples are shortest by UTF-8 byte
length and may be empty. Among equally short counterexamples, `vk` prefers
readable ones: letters, then digits, space, punctuation, non-ASCII text, and
control characters last (`vk '.' '[a-z]'` reports `"A"`, not `"\0"`). Quotes and control characters are escaped in the output.
The supported syntax and resource limits are described in the
[design notes](docs/design.md).

Use `--` before patterns that begin with a hyphen:

```sh
vk -- '-a' '[-]a'
```

Run `vk --help` for help or `vk --version` for the version.

| Exit code | Meaning |
| --- | --- |
| `0` | The patterns are equivalent, or the property checked by `--subset` or `--disjoint` holds. |
| `1` | The patterns differ, or the checked property does not hold. |
| `2` | Invalid arguments or comparison failure. |

Results are written to stdout; errors are written to stderr.

### Relations, subsets, and disjointness

`--relation` reports how the patterns' languages relate. Containment is one of
`equal`, `subset`, `superset`, or `incomparable`; disjointness is reported
separately because both can hold at once, for example when a pattern matches
nothing. Each region is shown with a shortest example, or `none` if it is
empty:

```sh
$ vk --relation 'ab' 'ab|ac'
containment: subset
disjoint: no
left minus right: none
right minus left: "ac"
intersection: "ab"
```

To check a single property, use `--subset` (every string matched by LEFT is
matched by RIGHT) or `--disjoint` (no string is matched by both). They exit `0`
when the property holds and `1` with a counterexample when it does not, which
suits CI checks such as "the new validator accepts everything the old one did":

```sh
$ vk --subset '[a-z]+' '[a-z0-9]+'
subset
right minus left: "0"

$ vk --subset '[a-z0-9]+' '[a-z]+'
not a subset
left minus right: "0"
```

When the subset holds, `vk` also reports a shortest string matched by RIGHT but
not LEFT: what widening a pattern added, or `none` if the patterns are equal.
Finding it takes a second search. If that search exceeds a limit, the subset
still holds, the exit status is still `0`, and the addition is reported as
`unknown`.

The single checks stop at the first counterexample, so a failing check is as
fast as the default comparison. `--relation` and a passing check may need to
explore every reachable pair of states, like proving equivalence. For a
superset check, swap the arguments to `--subset`. At most one of these options
can be given.

### JSON output

Use `--json` to print a single JSON object followed by a newline:

```sh
$ vk --json 'ab|ac' 'a(b|c)'
{"equivalent":true,"counterexample":null,"matches":null}

$ vk --json 'a(b|c)' 'a(b|c)*'
{"equivalent":false,"counterexample":"a","matches":"right"}
```

`equivalent` is a boolean. For different patterns, `counterexample` is the
distinguishing string and `matches` is `"left"` or `"right"`. Both fields are
`null` when the patterns are equivalent. An empty counterexample is `""`, which
is distinct from `null`. Object key order is not significant.

With `--relation`, the object has `containment`, a boolean `disjoint`, and
`left_minus_right`, `right_minus_left`, and `intersection` examples, each `null`
when the region is empty:

```sh
$ vk --json --relation 'ab' 'ab|ac'
{"containment":"subset","disjoint":false,"left_minus_right":null,"right_minus_left":"ac","intersection":"ab"}
```

With `--subset` or `--disjoint`, it has a boolean `holds` and a `counterexample`
that is `null` when the property holds:

```sh
$ vk --json --subset '[a-z0-9]+' '[a-z]+'
{"holds":false,"counterexample":"0"}
```

A passing `--subset` adds `right_minus_left`, which is `null` when the patterns
are equal. If that search exceeds a limit, `right_minus_left_error` holds the
reason instead:

```sh
$ vk --json --subset '[a-z]+' '[a-z0-9]+'
{"holds":true,"counterexample":null,"right_minus_left":"0"}
```

Exit codes are unchanged. Errors remain plain text on stderr and leave stdout
empty.

### Resource limits

Compilation and comparison use these limits by default:

| Option | Default | Applies to |
| --- | --- | --- |
| `-n, --nfa-limit SIZE` | `10MiB` | NFA memory |
| `-d, --dfa-limit SIZE` | `10MiB` | DFA memory, or the lazy DFA cache |
| `-t, --determinize-limit SIZE` | `10MiB` | Auxiliary memory used to build the full DFA |
| `-s, --state-limit COUNT` | `100000` | Distinct state pairs stored during comparison |

Size values accept whole numbers of bytes or a suffix: `B`, `KB`, `MB`, `GB`,
`TB`, `KiB`, `MiB`, `GiB`, or `TiB`. Suffixes are case-sensitive. Decimal units
use powers of 1000; binary units use powers of 1024. State pair limits are plain
integer counts. Each compilation limit applies separately to each pattern.

```sh
vk --dfa-limit 64MiB --state-limit 500000 'ab|ac' 'a(b|c)'
```

Use `none` to disable an individual limit. `0` sets a zero limit; it does not
disable the limit. Exceeding a limit reports an error and exits with status `2`.
The memory limits cover separate allocations, not total process memory.

By default (`--dfa auto`), if a pattern's full DFA would exceed the DFA or
determinization limit, `vk` falls back to a lazy DFA that builds only the
states the comparison reaches.
This lets patterns that differ on a short input be compared even when one of
them is too large to compile fully:

```sh
$ vk '(a|b)*a(a|b){20}' 'c'
different
counterexample: "c"
matches: right
```

The lazy DFA's cache is bounded by `--dfa-limit`; running out reports an error.
The fallback does not help when proving equivalence or finding a long
counterexample, because those need most of the states anyway.

`--dfa` selects the kind of DFA:

| `--dfa` | Behaviour |
| --- | --- |
| `auto` (default) | Full DFA, falling back to a lazy DFA when it exceeds a size limit |
| `full` | Full DFA only; exceeding a size limit is an error |
| `lazy` | Lazy DFA only, skipping the full build |

`--dfa lazy` avoids a full build that is expected to fail, which matters most
when the limits are raised. For example, with 1 GiB limits,
`vk x '(a|b)*a(a|b){20}'` spends 1.3 s and 417 MB on a full build that fails
before falling back, while `--dfa lazy` answers immediately in 3 MB. It can
fail where a full DFA succeeds, because lazy states use more memory, so it suits
patterns expected to differ on a short input.

In the library, patterns use a full DFA unless `CompileOptions::dfa_kind` selects
`DfaKind::Auto` or `DfaKind::Lazy`.

## Installation

Install from crates.io with Rust and Cargo:

```sh
cargo install --locked replicant-cli
```

Or install from a local checkout:

```sh
cargo install --locked --path cli
```

To run from the checkout without installing:

```sh
cargo run -p replicant-cli -- 'ab|ac' 'a(b|c)'
```

## Library

Add the library to a project with `cargo add replicant-regex`, or:

```toml
[dependencies]
replicant-regex = "0.2"
```

The library depends only on `regex-automata` and `regex-syntax`. The CLI and its
dependencies (`clap`, `serde`, `serde_json`) live in the separate
`replicant-cli` package.

```rust
use replicant_regex::{Comparison, Containment, Pattern, Side};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let left = Pattern::new("a(b|c)")?;
    let right = Pattern::new("a(b|c)*")?;

    if let Comparison::Different(example) = left.compare(&right)? {
        assert_eq!(example.input, "a");
        assert_eq!(example.matched_by, Side::Right);
    }

    let relation = left.relate(&right)?;
    assert_eq!(relation.containment(), Containment::Subset);
    assert_eq!(relation.right_minus_left.as_deref(), Some("a"));
    assert!(!relation.is_disjoint());

    // Single checks stop at the first counterexample.
    assert!(left.is_subset(&right)? && !left.is_disjoint(&right)?);
    assert_eq!(right.shortest_difference(&left)?.as_deref(), Some("a"));
    assert_eq!(left.shortest_intersection(&right)?.as_deref(), Some("ab"));
    Ok(())
}
```

## Development

The project is a Cargo workspace with two packages:

| Package | Path | Contents |
| --- | --- | --- |
| `replicant-regex` | `.` | The library |
| `replicant-cli` | `cli/` | The `vk` binary and its tests |
| `replicant-wasm` | `wasm/` | WebAssembly bindings for the web interface (not published) |

The web interface itself is a TypeScript app in `web/`; see
[`web/README.md`](web/README.md) to run it locally.

To run every test in both packages:

```sh
cargo test --workspace
```

`tests/differential.rs` generates random pattern pairs and checks every
comparison method against the [`regex`](https://crates.io/crates/regex) crate.
It runs 512 cases by default; set `PROPTEST_CASES` for a longer run:

```sh
PROPTEST_CASES=50000 cargo test --release --test differential
```

A failing case is shrunk to a minimal pair of patterns, and its seed is saved
in `tests/differential.proptest-regressions` so it is retried on later runs.
Commit that file along with the fix.

Run the formatting, compilation, and Clippy checks, which also confirm that
the library does not depend on the CLI's crates, with:

```sh
./scripts/check
```

The checks require the `rustfmt` and `clippy` components:

```sh
rustup component add rustfmt clippy
```

To run these checks before each commit, enable the Git hook in your clone:

```sh
git config --local core.hooksPath .githooks
```

The hook checks the working tree and rejects the commit if a check fails.
GitHub Actions runs the same checks and the tests on pushes and pull requests.

## Name

Replicant takes its name from *Blade Runner*. The film's Voight-Kampff test
distinguishes replicants from humans; this tool looks for an input that
distinguishes two regular expressions.

The command is named `vk`, after the Voight-Kampff test. The Rust packages are
named `replicant-regex` (library) and `replicant-cli` (command).

## License

`replicant-regex` is distributed under the terms of both the MIT License and the Apache License 2.0.

See the [LICENSE-MIT][mit] and [LICENSE-APACHE][apache] files for more details.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

[mit]: LICENSE-MIT
[apache]: LICENSE-APACHE
