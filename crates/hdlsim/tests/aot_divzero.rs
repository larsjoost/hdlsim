//! AOT division-by-zero stop-semantics coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_divzero")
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

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn check_stop(file: &str, top: &str, marker: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    for output in [&interpreted, &compiled] {
        let text = text(output);
        assert!(
            output.status.code() == Some(1)
                && text.contains("division by zero")
                && !text.contains(marker),
            "div-by-zero fixture {file} failed\n{text}"
        );
    }
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "div-by-zero must execute through AOT\n{stderr}"
    );
}

#[test]
fn procedural_div_zero_stops_immediately() {
    check_stop("div_zero.v", "aot_divzero_stop", "FAIL div continued");
}

#[test]
fn procedural_mod_zero_stops_immediately() {
    check_stop("mod_zero.v", "aot_divzero_mod", "FAIL mod continued");
}

#[test]
fn const_div_zero_stops_immediately() {
    check_stop(
        "const_div_zero.v",
        "aot_divzero_const",
        "FAIL const continued",
    );
}

#[test]
fn continuous_assign_div_zero_stops() {
    check_stop(
        "cont_assign_div.v",
        "aot_divzero_cont",
        "FAIL cont continued",
    );
}

#[test]
fn signed_div_zero_stops_immediately() {
    check_stop(
        "signed_div_zero.v",
        "aot_divzero_signed",
        "FAIL signed div continued",
    );
}

#[test]
fn signed_mod_zero_stops_immediately() {
    check_stop(
        "signed_mod_zero.v",
        "aot_divzero_signed_mod",
        "FAIL signed mod continued",
    );
}

#[test]
fn output_before_fault_is_preserved() {
    let interpreted = run_fixture("div_after_output.v", "aot_divzero_output", false);
    let compiled = run_fixture("div_after_output.v", "aot_divzero_output", true);
    for output in [&interpreted, &compiled] {
        let text = text(output);
        assert!(
            output.status.code() == Some(1)
                && text.contains("before y=06")
                && text.contains("division by zero")
                && !text.contains("FAIL output continued"),
            "output-preservation fixture failed\n{text}"
        );
    }
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "div-by-zero must execute through AOT\n{stderr}"
    );
}
