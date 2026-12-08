# Replicant

Replicant checks whether two regular expressions match exactly the same strings.
When they differ, it finds a shortest counterexample.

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
| `0` | The patterns are equivalent. |
| `1` | The patterns differ. |
| `2` | Invalid arguments or comparison failure. |

Results are written to stdout; errors are written to stderr.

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

If a pattern's full DFA would exceed the DFA or determinization limit, `vk`
falls back to a lazy DFA that builds only the states the comparison reaches.
This lets patterns that differ on a short input be compared even when one of
them is too large to compile fully:

```sh
$ vk '(a|b)*a(a|b){20}' 'c'
different
counterexample: "c"
matches: right
```

The lazy DFA's cache is bounded by `--dfa-limit`; running out reports an error.
Pass `--no-lazy-fallback` to report the compilation limit instead. In the
library the fallback is off by default; enable it with
`CompileOptions::lazy_fallback`.
The fallback does not help when proving equivalence or finding a long
counterexample, because those need most of the states anyway.

## Installation

Install from crates.io with Rust and Cargo:

```sh
cargo install --locked replicant-regex
```

Or install from a local checkout:

```sh
cargo install --path .
```

To run from the checkout without installing:

```sh
cargo run --bin vk -- 'ab|ac' 'a(b|c)'
```

## Library

To use the library without the CLI dependencies, disable default features:

```toml
[dependencies]
replicant-regex = { version = "0.1", default-features = false }
```

The default `cli` feature builds `vk` and enables `clap`, `serde`, and
`serde_json`. It is not needed for the library API. Normal `cargo install`
commands enable this feature automatically.

```rust
use replicant_regex::{Comparison, Pattern, Side};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let left = Pattern::new("a(b|c)")?;
    let right = Pattern::new("a(b|c)*")?;

    if let Comparison::Different(example) = left.compare(&right)? {
        assert_eq!(example.input, "a");
        assert_eq!(example.matched_by, Side::Right);
    }
    Ok(())
}
```

## Development

The project is written in Rust. To run the tests:

```sh
cargo test
```

To test the library without CLI dependencies:

```sh
cargo test --no-default-features
```

Run the formatting, compilation, and Clippy checks with:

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

The command is named `vk`, after the Voight-Kampff test. The Rust package is
named `replicant-regex`.

## License

`replicant-regex` is distributed under the terms of both the MIT License and the Apache License 2.0.

See the [LICENSE-MIT][mit] and [LICENSE-APACHE][apache] files for more details.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

[mit]: LICENSE-MIT
[apache]: LICENSE-APACHE
