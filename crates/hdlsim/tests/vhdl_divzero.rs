//! Integer division by zero is an error: the run must stop with a
//! diagnostic, not silently continue with 'x'. (Questa 2021.4 reports
//! "Integer divide by zero" as a hard error and refuses the design.)
//!
//! EXPECTED-RED bug spec: the kernel prints Q=x and keeps executing
//! (AFTER prints, exit 0) — a silent wrong answer on a math fault.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn integer_division_by_zero_is_an_error() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_divzero/tb_divzero.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_divzero"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success(),
        "the run must fail on the division fault\n{}{}",
        stdout,
        stderr
    );
    assert!(
        !stdout.contains("AFTER"),
        "statements after the fault must not execute\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("BEFORE"),
        "the statement before the fault must have executed\n{}{}",
        stdout,
        stderr
    );
}
