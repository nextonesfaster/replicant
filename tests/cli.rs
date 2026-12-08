use std::process::{Command, Output};

fn vk(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vk"))
        .args(args)
        .output()
        .unwrap()
}

fn assert_comparison(args: &[&str], code: i32, stdout: &str) {
    let output = vk(args);
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
    assert!(output.stderr.is_empty());
}

#[test]
fn equivalent_patterns_exit_zero() {
    assert_comparison(&["ab|ac", "a(b|c)"], 0, "equivalent\n");
    assert_comparison(&["", "a{0}"], 0, "equivalent\n");
}

#[test]
fn different_patterns_exit_one_and_report_the_accepting_side() {
    assert_comparison(
        &["a(b|c)", "a(b|c)*"],
        1,
        "different\ncounterexample: \"a\"\nmatches: right\n",
    );
    assert_comparison(
        &["a(b|c)*", "a(b|c)"],
        1,
        "different\ncounterexample: \"a\"\nmatches: left\n",
    );
}

#[test]
fn original_example_reports_the_empty_string() {
    assert_comparison(
        &["^(ab|ac)*$", "^a(b|c)*$"],
        1,
        "different\ncounterexample: \"\"\nmatches: left\n",
    );
}

#[test]
fn escapes_control_characters_quotes_and_backslashes() {
    for (pattern, escaped) in [
        (r"\n", r"\n"),
        (r"\r", r"\r"),
        (r"\t", r"\t"),
        (r"\x00", r"\0"),
        (r"\x1B", r"\u{1b}"),
        ("\"", "\\\""),
        (r"\\", r"\\"),
    ] {
        assert_comparison(
            &[pattern, "[a&&b]"],
            1,
            &format!("different\ncounterexample: \"{escaped}\"\nmatches: left\n"),
        );
    }
}

#[test]
fn preserves_readable_unicode() {
    assert_comparison(
        &["猫", "[a&&b]"],
        1,
        "different\ncounterexample: \"猫\"\nmatches: left\n",
    );
}

#[test]
fn double_dash_allows_patterns_that_look_like_options() {
    assert_comparison(&["--", "-a", "[-]a"], 0, "equivalent\n");
    assert_comparison(&["--", "--help", "--help"], 0, "equivalent\n");
}

#[test]
fn invalid_arguments_exit_two() {
    for args in [&[][..], &["a"], &["a", "b", "c"], &["--unknown"]] {
        let output = vk(args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("error:"), "{stderr}");
        assert!(stderr.contains("--help"), "{stderr}");
    }
}

#[test]
fn compile_errors_identify_the_pattern_and_exit_two() {
    for (args, side) in [(["[", "a"], "left"), (["a", "["], "right")] {
        let output = vk(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(&format!("vk: {side} pattern:")), "{stderr}");
        assert!(stderr.contains("unclosed character class"), "{stderr}");
    }
}

#[test]
fn unsupported_patterns_exit_two() {
    for pattern in [r"\bcat\b", r"(a)\1", "a(?=b)", r"(?-u:.)"] {
        let output = vk(&[pattern, "a"]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn compilation_limit_failure_exits_two() {
    let output = vk(&["a{1000000}", "a"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("left pattern:"), "{stderr}");
    assert!(stderr.contains("limit"), "{stderr}");
}

#[test]
fn large_patterns_fall_back_to_a_lazy_dfa() {
    assert_comparison(
        &["(a|b)*a(a|b){20}", "c"],
        1,
        "different\ncounterexample: \"c\"\nmatches: right\n",
    );
}

#[test]
fn dfa_full_reports_compile_limits() {
    for args in [
        &["--dfa", "full", "(a|b)*a(a|b){20}", "c"][..],
        &["--dfa=full", "-t", "0", "a", "a"],
    ] {
        let output = vk(args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("left pattern:"), "{stderr}");
        assert!(stderr.contains("limit"), "{stderr}");
    }
}

#[test]
fn dfa_kinds_give_the_same_answers() {
    for dfa in ["full", "auto", "lazy"] {
        assert_comparison(&["--dfa", dfa, "ab|ac", "a(b|c)"], 0, "equivalent\n");
        assert_comparison(
            &["--dfa", dfa, "foo", ".*foo.*"],
            1,
            "different\ncounterexample: \"afoo\"\nmatches: right\n",
        );
    }
    // Lazy DFAs skip the full build, so the determinization limit is unused.
    assert_comparison(&["--dfa", "lazy", "-t", "0", "a", "a"], 0, "equivalent\n");
    assert_comparison(
        &["--dfa", "lazy", "(a|b)*a(a|b){20}", "c"],
        1,
        "different\ncounterexample: \"c\"\nmatches: right\n",
    );
}

#[test]
fn invalid_dfa_kinds_exit_two() {
    for args in [&["--dfa", "eager", "a", "a"][..], &["--dfa", "a", "a"]] {
        let output = vk(args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn lazy_cache_exhaustion_exits_two() {
    let output = vk(&[
        "--dfa-limit",
        "1MiB",
        "--state-limit",
        "none",
        "(a|b)*a(a|b){20}",
        "(?:a|b)*a[ab]{20}",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("lazy DFA cache limit of 1048576 bytes for the left pattern"),
        "{stderr}"
    );
}

#[test]
fn relation_reports_each_region_and_exits_zero_only_when_equal() {
    assert_comparison(
        &["--relation", "ab", "ab|ac"],
        1,
        "containment: subset\ndisjoint: no\nleft minus right: none\nright minus left: \"ac\"\nintersection: \"ab\"\n",
    );
    assert_comparison(
        &["--relation", "ab|ac", "ab"],
        1,
        "containment: superset\ndisjoint: no\nleft minus right: \"ac\"\nright minus left: none\nintersection: \"ab\"\n",
    );
    assert_comparison(
        &["--relation", "a+", "b+"],
        1,
        "containment: incomparable\ndisjoint: yes\nleft minus right: \"a\"\nright minus left: \"b\"\nintersection: none\n",
    );
    // A pattern that matches nothing is both a subset and disjoint.
    assert_comparison(
        &["--relation", "[a&&b]", "a"],
        1,
        "containment: subset\ndisjoint: yes\nleft minus right: none\nright minus left: \"a\"\nintersection: none\n",
    );
    assert_comparison(
        &["--relation", "ab|ac", "a(b|c)"],
        0,
        "containment: equal\ndisjoint: no\nleft minus right: none\nright minus left: none\nintersection: \"ab\"\n",
    );
    assert_comparison(
        &["--relation", "--json", "ab", "ab|ac"],
        1,
        concat!(
            r#"{"containment":"subset","disjoint":false,"#,
            r#""left_minus_right":null,"right_minus_left":"ac","intersection":"ab"}"#,
            "\n"
        ),
    );
    assert_comparison(
        &["--json", "--relation", r"\x00|é", "é"],
        1,
        concat!(
            r#"{"containment":"superset","disjoint":false,"#,
            r#""left_minus_right":"\u0000","right_minus_left":null,"intersection":"é"}"#,
            "\n"
        ),
    );
}

#[test]
fn subset_and_disjoint_checks_exit_zero_when_they_hold() {
    assert_comparison(
        &["--subset", "ab", "ab|ac"],
        0,
        "subset\nright minus left: \"ac\"\n",
    );
    assert_comparison(
        &["--subset", "ab|ac", "ab"],
        1,
        "not a subset\nleft minus right: \"ac\"\n",
    );
    assert_comparison(
        &["--subset", "[a&&b]", "a"],
        0,
        "subset\nright minus left: \"a\"\n",
    );
    assert_comparison(&["--disjoint", "a+", "b+"], 0, "disjoint\n");
    assert_comparison(&["--disjoint", "[a&&b]", "a"], 0, "disjoint\n");
    assert_comparison(
        &["--disjoint", "[0-9]+", "[0-9]{1,2}"],
        1,
        "not disjoint\nintersection: \"0\"\n",
    );
    assert_comparison(
        &["--subset", "--json", "ab", "ab|ac"],
        0,
        "{\"holds\":true,\"counterexample\":null,\"right_minus_left\":\"ac\"}\n",
    );
    assert_comparison(
        &["--disjoint", "--json", "a*", "aa"],
        1,
        "{\"holds\":false,\"counterexample\":\"aa\"}\n",
    );
}

#[test]
fn passing_subset_checks_report_what_the_right_pattern_adds() {
    // Equal patterns add nothing.
    assert_comparison(
        &["--subset", "ab|ac", "a(b|c)"],
        0,
        "subset\nright minus left: none\n",
    );
    assert_comparison(
        &["--subset", "--json", "ab|ac", "a(b|c)"],
        0,
        "{\"holds\":true,\"counterexample\":null,\"right_minus_left\":null}\n",
    );
    // A failing check does not search for additions.
    assert_comparison(
        &["--subset", "--json", "ab|ac", "ab"],
        1,
        "{\"holds\":false,\"counterexample\":\"ac\"}\n",
    );
    // Disjointness checks are unchanged.
    assert_comparison(
        &["--disjoint", "--json", "a", "b"],
        0,
        "{\"holds\":true,\"counterexample\":null}\n",
    );
}

#[test]
fn failing_to_find_an_addition_keeps_the_proven_subset() {
    // The subset is proven within 100 pairs, but the shortest addition has
    // 1,000 characters.
    let args = ["-s", "100", "--subset", "abc", "abc|[a-z]{1000}"];
    assert_comparison(
        &args,
        0,
        "subset\nright minus left: unknown (comparison exceeded the limit of 100 state pairs)\n",
    );
    let mut json = args.to_vec();
    json.push("--json");
    assert_comparison(
        &json,
        0,
        concat!(
            r#"{"holds":true,"counterexample":null,"#,
            r#""right_minus_left_error":"comparison exceeded the limit of 100 state pairs"}"#,
            "\n"
        ),
    );
    // The addition search runs with the patterns swapped; errors must still
    // name the pattern whose cache ran out.
    assert_comparison(
        &[
            "--dfa",
            "lazy",
            "-d",
            "256KiB",
            "-s",
            "none",
            "--subset",
            "a",
            "a|(a|b)*a(a|b){20}",
        ],
        0,
        concat!(
            "subset\nright minus left: unknown (comparison exceeded the lazy DFA ",
            "cache limit of 262144 bytes for the right pattern)\n"
        ),
    );
}

#[test]
fn checks_stop_at_the_first_counterexample() {
    // Proving the converse would exceed the limit; finding "0" does not.
    assert_comparison(
        &["--state-limit", "100", "--subset", "[0-9]+", "[0-9]{1000}"],
        1,
        "not a subset\nleft minus right: \"0\"\n",
    );
    let output = vk(&["--state-limit", "100", "--subset", "[0-9]{1000}", "[0-9]+"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
}

#[test]
fn modes_are_mutually_exclusive() {
    for (first, second) in [
        ("--relation", "--subset"),
        ("--relation", "--disjoint"),
        ("--subset", "--disjoint"),
    ] {
        let output = vk(&[first, second, "a", "b"]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("cannot be used with"), "{stderr}");
    }
}

#[test]
fn mode_errors_leave_stdout_empty() {
    for mode in ["--relation", "--subset", "--disjoint"] {
        for json in [false, true] {
            let mut args = vec![mode, "--state-limit", "0", "a", "b"];
            if json {
                args.push("--json");
            }
            let output = vk(&args);
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stderr.contains("limit of 0 state pairs"), "{stderr}");
        }
    }
}

#[test]
fn help_and_version_exit_zero_without_comparing() {
    for flag in ["-h", "--help"] {
        let output = vk(&[flag]);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout.starts_with(concat!("replicant ", env!("CARGO_PKG_VERSION"), "\n")),
            "{stdout}"
        );
        assert!(
            stdout.contains("Usage: vk [OPTIONS] <LEFT> <RIGHT>"),
            "{stdout}"
        );
        if flag == "--help" {
            assert!(stdout.contains("whole-string matching"), "{stdout}");
            assert!(stdout.contains("Exit status is 0"), "{stdout}");
            assert!(stdout.contains("--relation reports"), "{stdout}");
        }
    }
    for flag in ["-V", "--version"] {
        assert_comparison(&[flag], 0, concat!("vk ", env!("CARGO_PKG_VERSION"), "\n"));
    }
}

#[cfg(unix)]
#[test]
fn rejects_non_utf8_arguments() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let output = Command::new(env!("CARGO_BIN_EXE_vk"))
        .arg(OsString::from_vec(vec![0xFF]))
        .arg("a")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn compilation_limits_can_be_set_or_disabled() {
    for flag in [
        "--nfa-limit",
        "-n",
        "--dfa-limit",
        "-d",
        "--determinize-limit",
        "-t",
    ] {
        let output = vk(&[flag, "0", "a", "a"]);
        if matches!(flag, "--determinize-limit" | "-t") {
            // Exceeding the determinization limit falls back to a lazy DFA.
            assert_eq!(output.status.code(), Some(0), "{output:?}");
        } else {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stderr.contains("left pattern:"), "{stderr}");
            assert!(stderr.contains("limit"), "{stderr}");
        }
        for size in ["2097152", "2MB", "2MiB", "none"] {
            assert_comparison(&[flag, size, "ab|ac", "a(b|c)"], 0, "equivalent\n");
        }
    }
    assert_comparison(
        &[
            "--nfa-limit",
            "none",
            "--dfa-limit",
            "none",
            "--determinize-limit",
            "none",
            "--state-limit=none",
            "ab|ac",
            "a(b|c)",
        ],
        0,
        "equivalent\n",
    );
}

#[test]
fn state_pair_limits_are_enforced() {
    for flag in ["--state-limit", "-s"] {
        for limit in ["0", "1"] {
            let output = vk(&[flag, limit, "a", "b"]);
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(
                stderr.contains(&format!("limit of {limit} state pairs")),
                "{stderr}"
            );
        }
        for limit in ["1000", "none"] {
            assert_comparison(
                &["a", "a|b", flag, limit],
                1,
                "different\ncounterexample: \"b\"\nmatches: right\n",
            );
        }
    }
    assert_comparison(
        &["-n2MiB", "-d2MiB", "-t2MiB", "-s1000", "ab|ac", "a(b|c)"],
        0,
        "equivalent\n",
    );
}

#[test]
fn invalid_limit_arguments_exit_two() {
    for flag in [
        "--nfa-limit",
        "--dfa-limit",
        "--determinize-limit",
        "--state-limit",
    ] {
        for value in [
            "-1",
            "1.5",
            "1XB",
            "1Kb",
            "1mib",
            "999999999999999999999999999999999999999999999999",
        ] {
            let argument = format!("{flag}={value}");
            let output = vk(&[&argument, "a", "b"]);
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stderr.contains(flag), "{stderr}");
        }
    }
    let output = vk(&["--state-limit", "1MiB", "a", "b"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn json_reports_equivalence_and_differences() {
    for (args, code, expected) in [
        (
            ["--json", "ab|ac", "a(b|c)"],
            0,
            serde_json::json!({"equivalent": true, "counterexample": null, "matches": null}),
        ),
        (
            ["--json", "a(b|c)", "a(b|c)*"],
            1,
            serde_json::json!({"equivalent": false, "counterexample": "a", "matches": "right"}),
        ),
        (
            ["--json", "a(b|c)*", "a(b|c)"],
            1,
            serde_json::json!({"equivalent": false, "counterexample": "a", "matches": "left"}),
        ),
        (
            ["--json", "(ab|ac)*", "a(b|c)*"],
            1,
            serde_json::json!({"equivalent": false, "counterexample": "", "matches": "left"}),
        ),
    ] {
        let output = vk(&args);
        assert_eq!(output.status.code(), Some(code));
        assert!(output.stderr.is_empty());
        let actual: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(
            output.stdout.iter().filter(|&&byte| byte == b'\n').count(),
            1
        );
        assert!(output.stdout.ends_with(b"\n"));
    }
}

#[test]
fn json_round_trips_control_characters_and_unicode() {
    for (pattern, input) in [
        (r"\x00", "\0"),
        (r"\n", "\n"),
        (r"\t", "\t"),
        (r"\x1B", "\x1B"),
        ("\"", "\""),
        (r"\\", "\\"),
        ("猫", "猫"),
    ] {
        let output = vk(&["--json", "-d2MiB", "-s1000", pattern, "[a&&b]"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "equivalent": false,
                "counterexample": input,
                "matches": "left",
            })
        );
        assert_eq!(
            output.stdout.iter().filter(|&&byte| byte == b'\n').count(),
            1
        );
    }
}

#[test]
fn json_errors_leave_stdout_empty() {
    for args in [
        vec!["--json", "[", "a"],
        vec!["--json", "a", r"\bcat\b"],
        vec!["--json", "--state-limit", "0", "a", "b"],
        vec!["--json", "--nfa-limit", "0", "a", "b"],
        vec!["--json", "--dfa-limit", "1Kb", "a", "b"],
        vec!["--json", "a"],
    ] {
        let output = vk(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}
