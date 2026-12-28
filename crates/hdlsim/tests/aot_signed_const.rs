use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "signed_sub_count.v",
        "signed_sub_count",
        "PASS signed sub count",
    ),
    (
        "signed_mul_count.v",
        "signed_mul_count",
        "PASS signed mul count",
    ),
    (
        "signed_neg_count.v",
        "signed_neg_count",
        "PASS signed neg count",
    ),
    (
        "signed_bnot_count.v",
        "signed_bnot_count",
        "PASS signed bnot count",
    ),
    (
        "signed_and_count.v",
        "signed_and_count",
        "PASS signed and count",
    ),
    (
        "signed_nested_count.v",
        "signed_nested_count",
        "PASS signed nested count",
    ),
    (
        "signed_both_count.v",
        "signed_both_count",
        "PASS signed both count",
    ),
    ("signed_index.v", "signed_index", "PASS signed index"),
    (
        "signed_case_item.v",
        "signed_case_item",
        "PASS signed case item",
    ),
    ("signed_delay.v", "signed_delay", "PASS signed delay"),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_signed_const")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if aot {
        command.arg("--aot");
    }
    command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(|line| {
            line.find("[note]")
                .map_or_else(|| line.to_string(), |index| line[index..].to_string())
        })
        .collect()
}

#[test]
fn signed_constant_forms_match_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL")
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
    }
}

fn check_fallback(file: &str, top: &str, expected: &str, diagnostic: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains(expected),
        "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && compiled_err.contains(diagnostic)
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
}

#[test]
fn rejected_signed_constant_forms_use_interpreter_fallback() {
    check_fallback(
        "signed_mixed_bitwise_count.v",
        "signed_mixed_bitwise_count",
        "PASS signed mixed bitwise count",
        "inexact replicate count",
    );
    check_fallback(
        "signed_wide_add_count.v",
        "signed_wide_add_count",
        "PASS signed wide add count",
        "inexact replicate count",
    );
    check_fallback(
        "signed_bare_count.v",
        "signed_bare_count",
        "PASS signed bare count",
        "inexact replicate count",
    );
    check_fallback(
        "signed_compare_count.v",
        "signed_compare_count",
        "PASS signed compare count",
        "inexact replicate count",
    );
}

#[test]
fn wrapped_signed_count_uses_interpreter_fallback() {
    check_fallback(
        "signed_zero_count.v",
        "signed_zero_count",
        "PASS signed zero count",
        "zero replicate count",
    );
}
