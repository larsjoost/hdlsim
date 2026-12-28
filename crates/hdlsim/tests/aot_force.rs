//! AOT guarded force/release execution and explicit-fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str)] = &[
    ("basic.v", "PASS force basic"),
    ("nba.v", "PASS force nba"),
    ("clock.v", "PASS force clock"),
    ("cross.v", "PASS force cross"),
    ("continuous_fallback.v", "PASS force continuous fallback"),
    ("net_release.v", "PASS force net release"),
    ("net_release_driver.v", "PASS force net release driver"),
    ("net_double_force.v", "PASS force net double"),
];

const FALLBACK_CASES: &[(&str, &str, &str)] = &[
    (
        "partial_fallback.v",
        "PASS force partial fallback",
        "force/release target",
    ),
    (
        "width_fallback.v",
        "PASS force width fallback",
        "force/release width",
    ),
    (
        "partial_write_fallback.v",
        "PASS force partial write fallback",
        "force/release partial write",
    ),
    (
        "pca_fallback.v",
        "PASS force pca fallback",
        "force/release unsupported write",
    ),
    (
        "cont_partial_fallback.v",
        "PASS force cont partial fallback",
        "force/release partial write",
    ),
];

const FAULT_CASES: &[&str] = &["eval.v", "force_eval_fallback.v"];

fn run_fixture(file: &str, aot: bool) -> Output {
    let stem = file
        .strip_suffix(".v")
        .expect("fixture has a Verilog extension");
    let top = format!("aot_force_{stem}");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_force")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if !aot {
        command.arg("--no-aot");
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
        .map(str::to_string)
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

fn assert_fallback(output: &Output, diagnostic: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(diagnostic)
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "fixture must fall back explicitly\n{stderr}"
    );
}

#[test]
fn guarded_force_forms_execute_through_aot() {
    for &(file, expected) in PASS_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        assert_success(&interpreted, expected);
        assert_success(&compiled, expected);
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert_aot(&compiled);
    }
}

#[test]
fn unsupported_force_forms_use_interpreter_fallback() {
    for &(file, expected, diagnostic) in FALLBACK_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        assert_success(&interpreted, expected);
        assert_success(&compiled, expected);
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert_fallback(&compiled, diagnostic);
    }
}

#[test]
fn faulting_force_expressions_use_interpreter_fallback() {
    for &file in FAULT_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        assert_eq!(interpreted.status.code(), Some(1), "{file}");
        assert_eq!(compiled.status.code(), Some(1), "{file}");
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert!(!text(&compiled).contains("FAIL force"), "{file}");
        assert_fallback(&compiled, "force/release faulting expression");
    }
}
