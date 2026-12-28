use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("pow_basic.v", "pow_basic", "PASS pow"),
    ("pow_signed.v", "pow_signed", "PASS pow signed"),
    ("pow_wide.v", "pow_wide", "PASS pow wide"),
    ("pow_constant.v", "pow_constant", "PASS pow constant"),
    (
        "pow_constant_divrem.v",
        "pow_constant_divrem",
        "PASS pow constant divrem",
    ),
    (
        "pow_constant_divrem.vhd",
        "pow_constant_divrem_vhdl",
        "PASS pow constant divrem vhdl",
    ),
    (
        "pow_constant_divrem_signed.v",
        "pow_constant_divrem_signed",
        "PASS pow constant divrem signed",
    ),
    (
        "pow_constant_divrem_signed.vhd",
        "pow_constant_divrem_signed_vhdl",
        "PASS pow constant divrem signed vhdl",
    ),
    (
        "pow_constant_signed_mul.v",
        "pow_constant_signed_mul",
        "PASS pow constant signed mul",
    ),
    (
        "pow_constant_signed_addsub.v",
        "pow_constant_signed_addsub",
        "PASS pow constant signed addsub",
    ),
    (
        "pow_constant_signed_exponent.v",
        "pow_constant_signed_exponent",
        "PASS pow constant signed exponent",
    ),
    (
        "pow_constant_signed_right.v",
        "pow_constant_signed_right",
        "PASS pow constant signed right",
    ),
    (
        "pow_constant_nested.v",
        "pow_constant_nested",
        "PASS pow constant nested",
    ),
    (
        "pow_index_nested.v",
        "pow_index_nested",
        "PASS pow index nested",
    ),
    (
        "pow_constant_signed_mixed.v",
        "pow_constant_signed_mixed",
        "PASS pow constant signed mixed",
    ),
    (
        "pow_constant_signed_nested.v",
        "pow_constant_signed_nested",
        "PASS pow constant signed nested",
    ),
    (
        "pow_constant_signed_extended.v",
        "pow_constant_signed_extended",
        "PASS pow constant signed extended",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_pow")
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
fn exponentiation_matches_interpreter_through_aot() {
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
fn too_wide_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_too_wide.v",
        "pow_too_wide",
        "PASS pow too wide fallback",
        "expression width 130 (>128)",
    );
}

#[test]
fn inexact_constant_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_constant_inexact.v",
        "pow_constant_inexact",
        "PASS pow constant inexact fallback",
        "inexact constant pow",
    );
}

#[test]
fn rejected_signed_constant_forms_use_interpreter_fallback() {
    check_fallback(
        "pow_constant_signed_sub_fallback.v",
        "pow_constant_signed_sub_fallback",
        "PASS pow constant signed sub fallback",
        "non-constant index/count",
    );
}

#[test]
fn negative_signed_exponent_uses_interpreter_fallback() {
    check_fallback(
        "pow_constant_signed_neg_exponent_fallback.v",
        "pow_constant_signed_neg_exponent_fallback",
        "PASS pow constant signed neg exponent fallback",
        "zero replicate count",
    );
}

#[test]
fn signed_divrem_constant_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_constant_divrem_signed_fallback.v",
        "pow_constant_divrem_signed_fallback",
        "PASS pow constant divrem signed fallback",
        "inexact constant pow",
    );
    check_fallback(
        "pow_constant_divrem_wide_signed_fallback.v",
        "pow_constant_divrem_wide_signed_fallback",
        "PASS pow constant divrem wide signed fallback",
        "inexact constant pow",
    );
}

#[test]
fn wide_signed_mul_constant_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_constant_wide_signed_mul_fallback.v",
        "pow_constant_wide_signed_mul_fallback",
        "PASS pow constant wide signed mul fallback",
        "inexact constant pow",
    );
}

#[test]
fn wide_signed_add_constant_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_constant_wide_signed_add_fallback.v",
        "pow_constant_wide_signed_add_fallback",
        "PASS pow constant wide signed add fallback",
        "inexact constant pow",
    );
}
