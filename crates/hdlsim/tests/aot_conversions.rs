//! AOT VHDL resize and integer-conversion regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_conversions/aot_conversions.vhd");
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if !aot {
        command.arg("--no-aot");
    }
    command
        .args(["--top", "conversion_test", "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

#[test]
fn resize_and_to_integer_match_interpreter() {
    let interpreted = run_fixture(false);
    let compiled = run_fixture(true);
    let interpreted_stdout = String::from_utf8_lossy(&interpreted.stdout);
    let interpreted_stderr = String::from_utf8_lossy(&interpreted.stderr);
    let compiled_stdout = String::from_utf8_lossy(&compiled.stdout);
    let compiled_stderr = String::from_utf8_lossy(&compiled.stderr);

    assert!(
        interpreted.status.success()
            && interpreted_stdout.contains("16 assertion(s) evaluated")
            && !interpreted_stdout.contains("FAIL")
            && !interpreted_stderr.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_stdout}{interpreted_stderr}"
    );
    assert!(
        compiled.status.success()
            && !compiled_stdout.contains("FAIL")
            && !compiled_stderr.contains("FAIL"),
        "AOT fixture failed\n{compiled_stdout}{compiled_stderr}"
    );
    assert!(
        compiled_stderr.contains("AOT run")
            && !compiled_stderr.contains("falling back to interpreter"),
        "fixture must execute through AOT\n{compiled_stderr}"
    );
}
