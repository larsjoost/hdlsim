//! AOT real-signal support regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const CASES: &[(&str, &str, &str)] = &[
    ("real_signal.v", "aot_real_signal", "PASS real signal"),
    (
        "real_signal.vhd",
        "aot_real_signal_vhdl",
        "PASS real signal vhdl",
    ),
    ("real_arith.v", "aot_real_arith_v", "PASS real arith v"),
    ("real_arith.vhd", "aot_real_arith", "PASS real arith"),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_real")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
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

#[test]
fn real_signals_compile_and_run_with_aot() {
    for &(file, top, expected) in CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must compile and run with AOT\n{compiled_out}{compiled_err}"
        );
    }
}
