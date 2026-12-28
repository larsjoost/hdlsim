//! AOT dynamic part-select write regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_dynamic_lhs")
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

#[test]
fn constant_width_dynamic_writes_match_interpreter() {
    for (file, top, expected) in [
        ("dynamic_lhs.v", "dynamic_lhs", "PASS dynamic lhs"),
        (
            "dynamic_lhs.vhd",
            "dynamic_lhs_vhdl",
            "5 assertion(s) evaluated",
        ),
    ] {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let interpreted_stdout = String::from_utf8_lossy(&interpreted.stdout);
        let interpreted_stderr = String::from_utf8_lossy(&interpreted.stderr);
        let compiled_stdout = String::from_utf8_lossy(&compiled.stdout);
        let compiled_stderr = String::from_utf8_lossy(&compiled.stderr);

        assert!(
            interpreted.status.success()
                && interpreted_stdout.contains(expected)
                && !interpreted_stdout.contains("FAIL")
                && !interpreted_stderr.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_stdout}{interpreted_stderr}"
        );
        assert!(
            compiled.status.success()
                && !compiled_stdout.contains("FAIL")
                && !compiled_stderr.contains("FAIL"),
            "AOT fixture {file} failed\n{compiled_stdout}{compiled_stderr}"
        );
        assert!(
            compiled_stderr.contains("AOT run")
                && !compiled_stderr.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_stderr}"
        );
    }
}

#[test]
fn dynamic_bit_index_writes_match_interpreter() {
    let interpreted = run_fixture("dynamic_idx_lhs.v", "dynamic_idx_lhs", false);
    let compiled = run_fixture("dynamic_idx_lhs.v", "dynamic_idx_lhs", true);
    let interpreted_stdout = String::from_utf8_lossy(&interpreted.stdout);
    let interpreted_stderr = String::from_utf8_lossy(&interpreted.stderr);
    let compiled_stdout = String::from_utf8_lossy(&compiled.stdout);
    let compiled_stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        interpreted.status.success()
            && interpreted_stdout.contains("PASS dynamic idx lhs")
            && !interpreted_stdout.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_stdout}{interpreted_stderr}"
    );
    assert!(
        compiled.status.success()
            && compiled_stdout.contains("PASS dynamic idx lhs")
            && !compiled_stdout.contains("FAIL"),
        "AOT fixture failed\n{compiled_stdout}{compiled_stderr}"
    );
    assert!(
        compiled_stderr.contains("AOT run")
            && !compiled_stderr.contains("falling back to interpreter"),
        "dynamic bit-index writes must execute through AOT\n{compiled_stderr}"
    );
}

#[test]
fn variable_width_writes_match_interpreter() {
    let interpreted = run_fixture("dynamic_width_lhs.vhd", "dynamic_width_lhs", false);
    let compiled = run_fixture("dynamic_width_lhs.vhd", "dynamic_width_lhs", true);
    let interpreted_stdout = String::from_utf8_lossy(&interpreted.stdout);
    let interpreted_stderr = String::from_utf8_lossy(&interpreted.stderr);
    let compiled_stdout = String::from_utf8_lossy(&compiled.stdout);
    let compiled_stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        interpreted.status.success()
            && interpreted_stdout.contains("PASS dynamic width lhs")
            && interpreted_stdout.contains("4 assertion(s) evaluated")
            && !interpreted_stdout.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_stdout}{interpreted_stderr}"
    );
    assert!(
        compiled.status.success()
            && compiled_stdout.contains("PASS dynamic width lhs")
            && !compiled_stdout.contains("FAIL")
            && !compiled_stderr.contains("assertion failed"),
        "AOT fixture failed\n{compiled_stdout}{compiled_stderr}"
    );
    assert!(
        compiled_stderr.contains("AOT run")
            && !compiled_stderr.contains("falling back to interpreter"),
        "variable-width write must execute through AOT\n{compiled_stderr}"
    );
}
