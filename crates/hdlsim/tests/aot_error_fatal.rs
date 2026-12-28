//! AOT error, warning, info, and fatal exit-semantics coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_error_fatal")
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

#[test]
fn nonfatal_messages_continue_through_aot() {
    let interpreted = run_fixture("error_continue.v", "aot_error_continue", false);
    let compiled = run_fixture("error_continue.v", "aot_error_continue", true);
    for output in [&interpreted, &compiled] {
        let text = text(output);
        assert!(
            output.status.success()
                && text.contains("expected warning")
                && text.contains("expected info")
                && text.contains("expected error")
                && text.contains("PASS error continue"),
            "nonfatal fixture failed\n{text}"
        );
    }
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "nonfatal messages must execute through AOT\n{stderr}"
    );
}

#[test]
fn fatal_stops_with_exit_one_through_aot() {
    let interpreted = run_fixture("fatal_stop.v", "aot_fatal_single", false);
    let compiled = run_fixture("fatal_stop.v", "aot_fatal_single", true);
    for output in [&interpreted, &compiled] {
        let text = text(output);
        assert!(
            output.status.code() == Some(1)
                && text.contains("expected fatal")
                && !text.contains("FAIL fatal continued"),
            "fatal fixture failed\n{text}"
        );
    }
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fatal messages must execute through AOT\n{stderr}"
    );
}
