use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "complex.vhd",
        "aot_edge_complex",
        "PASS edge complex",
        "5 assertion(s) evaluated",
    ),
    (
        "complex_fallback.vhd",
        "aot_edge_complex_fallback",
        "PASS edge complex fallback",
        "0 assertion(s) evaluated",
    ),
    (
        "prev.vhd",
        "aot_edge_prev",
        "PASS edge prev",
        "2 assertion(s) evaluated",
    ),
    (
        "blocking.vhd",
        "aot_edge_blocking",
        "PASS edge blocking",
        "2 assertion(s) evaluated",
    ),
    (
        "continuous.vhd",
        "aot_edge_cont",
        "PASS edge cont",
        "2 assertion(s) evaluated",
    ),
    (
        "delayed.vhd",
        "aot_edge_delayed",
        "PASS edge delayed",
        "1 assertion(s) evaluated",
    ),
    (
        "stateful.vhd",
        "aot_edge_stateful",
        "PASS edge stateful",
        "2 assertion(s) evaluated",
    ),
    (
        "mem_fallback.vhd",
        "aot_edge_mem_fallback",
        "PASS edge mem fallback",
        "1 assertion(s) evaluated",
    ),
    (
        "wide_fallback.vhd",
        "aot_edge_wide_fallback",
        "PASS edge wide fallback",
        "4 assertion(s) evaluated",
    ),
];

const FALLBACK_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "complex_negated_fallback.vhd",
        "aot_edge_complex_negated_fallback",
        "PASS edge complex negated fallback",
        "edge expression on complex operand",
    ),
    (
        "partial_fallback.vhd",
        "aot_edge_partial_fallback",
        "PASS edge partial fallback",
        "edge expression on partially written signal",
    ),
    (
        "partial_cont_fallback.vhd",
        "aot_edge_partial_cont_fallback",
        "PASS edge partial cont fallback",
        "edge expression on partially written signal",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_edge_expr")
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
    let (stdout, _) = text(output);
    stdout
        .lines()
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
        })
        .map(str::to_string)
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
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{compiled_err}"
    );
}

fn check_fallback_case(file: &str, top: &str, expected: &str, diagnostic: &str) {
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

#[test]
fn edge_expressions_execute_through_aot() {
    for &(file, top, expected, assertions) in AOT_CASES {
        check_aot_case(file, top, expected, assertions);
    }
}

#[test]
fn unsupported_edge_expressions_use_interpreter_fallback() {
    for &(file, top, expected, diagnostic) in FALLBACK_CASES {
        check_fallback_case(file, top, expected, diagnostic);
    }
}

fn check_4state_fixture(file: &str, top: &str, expected: &str) {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_edge_expr")
        .join(file);
    let run = |aot: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
        command.arg("--no-cache").arg("run");
        if aot {
            command.arg("--aot-4state");
        } else {
            command.arg("--no-aot");
        }
        command
            .args(["--top", top, "--max-wall", "30s"])
            .arg(&fixture)
            .output()
            .expect("hdlsim runs")
    };
    let interpreted = run(false);
    let compiled = run(true);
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
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT in 4-state mode\n{compiled_out}{compiled_err}"
    );
    assert_eq!(
        transcript(&interpreted),
        transcript(&compiled),
        "fixture {file}"
    );
}

#[test]
fn partial_write_edge_expressions_match_interpreter_through_aot_4state() {
    for (file, top, expected) in [
        (
            "partial_fallback.vhd",
            "aot_edge_partial_fallback",
            "PASS edge partial fallback",
        ),
        (
            "partial_cont_fallback.vhd",
            "aot_edge_partial_cont_fallback",
            "PASS edge partial cont fallback",
        ),
        (
            "complex_fallback.vhd",
            "aot_edge_complex_fallback",
            "PASS edge complex fallback",
        ),
        (
            "complex_negated_fallback.vhd",
            "aot_edge_complex_negated_fallback",
            "PASS edge complex negated fallback",
        ),
        (
            "wide_fallback.vhd",
            "aot_edge_wide_fallback",
            "PASS edge wide fallback",
        ),
    ] {
        check_4state_fixture(file, top, expected);
    }
}
