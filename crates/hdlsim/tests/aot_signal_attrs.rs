//! AOT runtime signal-attribute regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_signal_attrs")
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

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_passing(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

#[test]
fn runtime_vector_lengths_execute_through_aot() {
    let interpreted = run_fixture("length.vhd", "aot_attr_length", false);
    let compiled = run_fixture("length.vhd", "aot_attr_length", true);
    assert_passing(&interpreted, "PASS runtime attr length");
    assert_passing(&compiled, "PASS runtime attr length");
    assert!(text(&interpreted).contains("2 assertion(s) evaluated"));
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "runtime vector lengths must execute through AOT\n{stderr}"
    );
}

#[test]
fn unsupported_runtime_attributes_use_interpreter_fallback() {
    let interpreted = run_fixture("bound_fallback.vhd", "aot_attr_bound_fallback", false);
    let compiled = run_fixture("bound_fallback.vhd", "aot_attr_bound_fallback", true);
    assert_passing(&interpreted, "PASS runtime attr bound fallback");
    assert_passing(&compiled, "PASS runtime attr bound fallback");
    assert!(text(&interpreted).contains("1 assertion(s) evaluated"));
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("signal attribute 'high'")
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "unsupported runtime attributes must fall back explicitly\n{stderr}"
    );
}
