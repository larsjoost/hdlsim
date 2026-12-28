//! AOT streaming-operator regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_stream")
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

fn assert_passing(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

#[test]
fn exact_streams_execute_through_aot() {
    for (file, top, expected) in [
        ("exact.v", "aot_stream_exact", "PASS stream exact"),
        ("wide.v", "aot_stream_wide", "PASS stream wide"),
    ] {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_passing(&interpreted, expected);
        assert_passing(&compiled, expected);
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{stderr}"
        );
    }
}

#[test]
fn short_top_chunk_uses_interpreter_fallback() {
    let interpreted = run_fixture("short_fallback.v", "aot_stream_short", false);
    let compiled = run_fixture("short_fallback.v", "aot_stream_short", true);
    assert_passing(&interpreted, "PASS stream short fallback");
    assert_passing(&compiled, "PASS stream short fallback");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("stream with short top chunk")
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "X-producing streams must fall back explicitly\n{stderr}"
    );
}
