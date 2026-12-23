//! AOT SVA-lite execution, failure, and explicit-fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, usize)] = &[
    ("immediate.v", "PASS sva immediate", 1),
    ("concurrent.v", "PASS sva concurrent", 2),
    ("next.v", "PASS sva next", 2),
    ("cycle.v", "PASS sva cycle", 2),
];

const FAIL_CASES: &[(&str, &str, usize)] = &[
    ("immediate_fail.v", "PASS sva immediate fail", 1),
    ("concurrent_fail.v", "PASS sva concurrent fail", 1),
    ("delayed_fail.v", "PASS sva delayed fail", 2),
    ("scope.v", "PASS sva scope", 1),
];

fn run_fixture(file: &str, aot: bool) -> Output {
    let stem = file
        .strip_suffix(".v")
        .expect("fixture has a Verilog extension");
    let top = format!("aot_sva_{stem}");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_sva")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if aot {
        command.arg("--aot");
    }
    command
        .args(["--top", &top, "--max-wall", "30s"])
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(|line| {
            line.find("[error] assertion failed")
                .map_or_else(|| line.to_string(), |start| line[start..].to_string())
        })
        .collect()
}

fn assert_success(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

fn assert_aot(output: &Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fixture must execute through AOT\n{stderr}"
    );
}

#[test]
fn passing_sva_forms_execute_through_aot() {
    for &(file, expected, assertions) in PASS_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        assert_success(&interpreted, expected);
        assert_success(&compiled, expected);
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        let summary = format!("({assertions} assertion(s) evaluated)");
        assert!(
            String::from_utf8_lossy(&interpreted.stdout).contains(&summary),
            "interpreter did not evaluate the expected assertions for {file}"
        );
        assert_aot(&compiled);
    }
}

#[test]
fn failing_sva_forms_continue_and_match_interpreter() {
    for &(file, expected, failures) in FAIL_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        for output in [&interpreted, &compiled] {
            assert_eq!(output.status.code(), Some(1), "{file}\n{}", text(output));
            assert!(text(output).contains(expected), "{file}\n{}", text(output));
        }
        let interpreted_transcript = transcript(&interpreted);
        let compiled_transcript = transcript(&compiled);
        assert_eq!(interpreted_transcript, compiled_transcript, "{file}");
        let recorded = compiled_transcript
            .iter()
            .filter(|line| line.starts_with("[error] assertion failed"))
            .count();
        assert_eq!(recorded, failures, "{file}");
        assert_aot(&compiled);
    }
}

#[test]
fn unsupported_sva_expressions_use_interpreter_fallback() {
    let interpreted = run_fixture("call_fallback.v", false);
    let compiled = run_fixture("call_fallback.v", true);
    assert_success(&interpreted, "PASS sva call fallback");
    assert_success(&compiled, "PASS sva call fallback");
    assert_eq!(transcript(&interpreted), transcript(&compiled));
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("unsupported expr")
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "unsupported SVA expressions must fall back explicitly\n{stderr}"
    );
}
