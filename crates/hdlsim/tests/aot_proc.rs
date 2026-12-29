//! Procedure call support: process-local procedures called via
//! `Stmt::SysCall` compile under AOT when they stay within the minimal
//! subset (all-In constant formals, read-only uplevel, no copy-back).
//! Procedures are emitted as `&self` methods returning `()` — statements,
//! not nested expressions, so the borrow checker is not a concern.
//! Out/inout copy-back and write uplevel need `&mut self` and remain
//! interpreter fallbacks (Phase 2.7.4/2.7.5).

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[
    ("basic.vhd", "aot_proc_basic", "PASS proc basic"),
    ("out_param.vhd", "aot_proc_out", "PASS proc out"),
    (
        "write_uplevel.vhd",
        "aot_proc_write_uplevel",
        "PASS proc write uplevel",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_proc")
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

fn notes(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.find("[note]").map(|i| line[i..].to_string()))
        .collect()
}

#[test]
fn procedure_calls_execute_through_aot() {
    for &(file, top, expected) in PASS_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let interpreted_out = String::from_utf8_lossy(&interpreted.stdout);
        let compiled_out = String::from_utf8_lossy(&compiled.stdout);
        let compiled_err = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            interpreted.status.success() && interpreted_out.contains(expected),
            "interpreter must pass {file}\n{interpreted_out}"
        );
        assert!(
            compiled.status.success() && compiled_out.contains(expected),
            "AOT must pass {file}\n{compiled_out}{compiled_err}"
        );
        assert_eq!(
            notes(&interpreted),
            notes(&compiled),
            "{file}: notes must match interpreter"
        );
        assert!(
            compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
            "{file}: must execute through AOT\n{compiled_err}"
        );
    }
}
