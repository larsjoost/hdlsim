//! AOT matching-operator semantics and explicit fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "match_eq.vhd",
        "aot_match_eq",
        "PASS match eq",
        "5 assertion(s) evaluated",
    ),
    (
        "match_signed.vhd",
        "aot_match_signed",
        "PASS match signed",
        "4 assertion(s) evaluated",
    ),
    (
        "match_literals.vhd",
        "aot_match_literals",
        "PASS match literals",
        "4 assertion(s) evaluated",
    ),
    (
        "match_narrow.vhd",
        "aot_match_narrow",
        "PASS match narrow",
        "3 assertion(s) evaluated",
    ),
    (
        "match_stateless.vhd",
        "aot_match_stateless",
        "PASS match stateless",
        "2 assertion(s) evaluated",
    ),
    (
        "match_rel.vhd",
        "aot_match_rel",
        "PASS match rel",
        "1 assertion(s) evaluated",
    ),
    (
        "match_rel_supported.vhd",
        "aot_match_rel_supported",
        "PASS match rel supported",
        "7 assertion(s) evaluated",
    ),
    (
        "match_rel_signed.vhd",
        "aot_match_rel_signed",
        "PASS match rel signed",
        "5 assertion(s) evaluated",
    ),
    (
        "match_rel_stateless.vhd",
        "aot_match_rel_stateless",
        "PASS match rel stateless",
        "2 assertion(s) evaluated",
    ),
    (
        "match_rel_wide.vhd",
        "aot_match_rel_wide",
        "PASS match rel wide",
        "7 assertion(s) evaluated",
    ),
    (
        "match_known_literal_left.vhd",
        "aot_match_known_literal_left",
        "PASS match known literal left",
        "4 assertion(s) evaluated",
    ),
    (
        "match_known_literal_left_rel.vhd",
        "aot_match_known_literal_left_rel",
        "PASS match known literal left rel",
        "5 assertion(s) evaluated",
    ),
];

const FALLBACK_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "match_eq_fallback.vhd",
        "aot_match_eq_fallback",
        "PASS match eq fallback",
        "matching equality runtime choice",
    ),
    (
        "match_meta_literal_left_fallback.vhd",
        "aot_match_meta_literal_left_fallback",
        "PASS match meta literal left fallback",
        "matching equality runtime choice",
    ),
    (
        "match_meta_fallback.vhd",
        "aot_match_meta_fallback",
        "PASS match meta fallback",
        "matching equality metavalue choice",
    ),
    (
        "match_rel_runtime_fallback.vhd",
        "aot_match_rel_runtime_fallback",
        "PASS match rel runtime fallback",
        "matching relational runtime choice",
    ),
    (
        "match_rel_meta_fallback.vhd",
        "aot_match_rel_meta_fallback",
        "PASS match rel meta fallback",
        "matching relational metavalue choice",
    ),
    (
        "match_meta_literal_left_rel_fallback.vhd",
        "aot_match_meta_literal_left_rel_fallback",
        "PASS match meta literal left rel fallback",
        "matching relational runtime choice",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_matching")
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

fn check_aot_case(file: &str, top: &str, expected: &str, assertions: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && interpreted_out.contains(assertions)
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn literal_matching_operators_execute_through_aot() {
    for &(file, top, expected, assertions) in AOT_CASES {
        check_aot_case(file, top, expected, assertions);
    }
}

#[test]
fn unsupported_matching_forms_use_interpreter_fallback() {
    for &(file, top, expected, diagnostic) in FALLBACK_CASES {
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
                && compiled_err.contains(diagnostic)
                && compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT run"),
            "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
        );
    }
}
