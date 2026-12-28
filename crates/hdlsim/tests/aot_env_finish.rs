//! AOT std.env.finish status propagation regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_env_finish/finish_status.vhd");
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
fn finish_status_matches_interpreter_through_aot() {
    for (top, expected, code) in [
        ("aot_env_finish", "PASS env finish status", 3),
        ("aot_env_finish_dynamic", "PASS env finish dynamic", 3),
        ("aot_env_finish_negative", "PASS env finish negative", 255),
        ("aot_env_finish_default", "PASS env finish default", 0),
    ] {
        let interpreted = run_fixture(top, false);
        let compiled = run_fixture(top, true);
        for output in [&interpreted, &compiled] {
            let text = text(output);
            assert!(
                output.status.code() == Some(code)
                    && text.contains(expected)
                    && !text.contains("FAIL"),
                "fixture {top} failed with status {:?}\n{text}",
                output.status.code()
            );
        }
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
            "fixture {top} must execute through AOT\n{stderr}"
        );
    }
}
