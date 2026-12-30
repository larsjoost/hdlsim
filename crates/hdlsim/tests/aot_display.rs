//! AOT display and write formatting regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_display")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if !aot {
        command.arg("--no-aot");
    }
    command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_display")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if aot {
        command.arg("--aot-4state");
    } else {
        command.arg("--no-aot");
    }
    command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn output_lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(str::to_string)
        .collect()
}

fn assert_output(output: &Output, expected: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(expected) && !text(output).contains("FAIL"),
        "fixture failed\n{}",
        text(output)
    );
}

fn check_aot_case(file: &str, top: &str, expected: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    assert_output(&interpreted, expected);
    assert_output(&compiled, expected);
    assert_eq!(
        output_lines(&interpreted),
        output_lines(&compiled),
        "fixture {file}"
    );
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{stderr}"
    );
}

#[test]
fn display_arguments_match_interpreter_through_aot() {
    for (file, top, expected) in [
        (
            "multi.v",
            "aot_display_multi",
            "A2a05\nB2aC05\n2a05\nD{a}2a\nPASS display multi\n",
        ),
        (
            "formats.v",
            "aot_display_formats",
            "hex=05 dec=5 bin=00000101 oct=x05 char=A str=Hi time=10000\n\
             unknown=%q trailing05\n\
             widths=x5 x0000000000000005 x5 x000000000000000000005 dec=5\n\
             missing=\n\
             PASS display formats\n",
        ),
        (
            "short_strings.v",
            "aot_display_short_strings",
            "short=! pair=!B literal=!\nshort=\" pair=\"C\nPASS display short strings\n",
        ),
        (
            "float.v",
            "aot_display_float",
            "fixed=1.500000 unsigned=255.000000 signed=254.000000 wide=5.000000 expr=3.000000 exp=1.5e0 general=1.5\n\
             PASS display float\n",
        ),
        (
            "proven_calls.v",
            "aot_display_proven_calls",
            "calls=5.000000 6.000000 St05\nPASS display proven calls\n",
        ),
        (
            "scope.v",
            "aot_display_scope",
            "top=aot_display_scope value=7\n\
             child=aot_display_scope.uut value=9\n\
             PASS display scope\n",
        ),
        // Direct self-recursion admitted since PR #565 (call_guard depth counter).
        (
            "recursive_call.v",
            "aot_display_recursive_call",
            "bad=0.000000\nPASS display recursive call",
        ),
    ] {
        check_aot_case(file, top, expected);
    }
}

#[test]
fn display_real_calls_match_interpreter_through_aot() {
    for (file, top, expected) in [
        (
            "real_call_fallback.v",
            "aot_display_real_call_fallback",
            "bad=4609434218613702656.000000\nPASS display real call fallback\n",
        ),
        (
            "real_call_locals.v",
            "aot_display_real_call_locals",
            "call=4613937818241073152.000000\nPASS display real call locals\n",
        ),
    ] {
        check_aot_case(file, top, expected);
    }
}

fn check_fallback_case(file: &str, top: &str, expected: &str, diagnostic: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    assert_output(&interpreted, expected);
    assert_output(&compiled, expected);
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains(diagnostic)
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "fixture {file} must fall back explicitly\n{stderr}"
    );
}

#[test]
fn unsupported_display_forms_use_interpreter_fallback() {
    for (file, top, expected, diagnostic) in [
        (
            "float_unknown_fallback.v",
            "aot_display_float_unknown_fallback",
            "bad=x\nPASS display float unknown fallback",
            "display float argument",
        ),
        (
            "unknown_call_fallback.v",
            "aot_display_unknown_call_fallback",
            "bad=x\nPASS display unknown call fallback",
            "display float argument",
        ),
        (
            "short_unknown_fallback.v",
            "aot_display_short_unknown_fallback",
            "bad=\nPASS display short unknown fallback",
            "display string argument",
        ),
    ] {
        check_fallback_case(file, top, expected, diagnostic);
    }
}

#[test]
fn display_wide_literal_matches_interpreter_through_aot() {
    let file = "unsupported_wide.v";
    let top = "aot_display_wide_fallback";
    let expected = "wide=x00000000000000000000000000000001\nPASS display wide fallback";
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    assert_output(&interpreted, expected);
    assert_output(&compiled, expected);
    assert_eq!(
        output_lines(&interpreted),
        output_lines(&compiled),
        "fixture {file}"
    );
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{stderr}"
    );
}

#[test]
fn display_float_args_match_interpreter_through_aot_4state() {
    for (file, top, expected) in [
        (
            "float_unknown_fallback.v",
            "aot_display_float_unknown_fallback",
            "bad=x\nPASS display float unknown fallback",
        ),
        (
            "unknown_call_fallback.v",
            "aot_display_unknown_call_fallback",
            "bad=x\nPASS display unknown call fallback",
        ),
        (
            "real_call_fallback.v",
            "aot_display_real_call_fallback",
            "bad=4609434218613702656.000000\nPASS display real call fallback",
        ),
        (
            "real_call_locals.v",
            "aot_display_real_call_locals",
            "call=4613937818241073152.000000\nPASS display real call locals",
        ),
    ] {
        let interpreted = run_fixture_4state(file, top, false);
        let compiled = run_fixture_4state(file, top, true);
        assert_output(&interpreted, expected);
        assert_output(&compiled, expected);
        assert_eq!(
            output_lines(&interpreted),
            output_lines(&compiled),
            "fixture {file}"
        );
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{stderr}"
        );
    }
}

#[test]
fn display_string_x_args_match_interpreter_through_aot_4state() {
    let file = "short_unknown_fallback.v";
    let top = "aot_display_short_unknown_fallback";
    let expected = "bad=\nPASS display short unknown fallback";
    let interpreted = run_fixture_4state(file, top, false);
    let compiled = run_fixture_4state(file, top, true);
    assert_output(&interpreted, expected);
    assert_output(&compiled, expected);
    assert_eq!(
        output_lines(&interpreted),
        output_lines(&compiled),
        "fixture {file}"
    );
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{stderr}"
    );
}
