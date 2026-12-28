//! $display %t and %v formats (bugs 26a/26b).
//!
//! Rule (IEEE 1800 Table 13-7): %t prints the simulation time scaled to the
//! module's timescale precision; %v prints a wire's strength format
//! (strong 1 = St1).
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! timescale 1ns/1ps):
//! - 26a: 5ns must print as 5000 with %t. hdlsim prints 5000000 — internal
//!   femtoseconds, ignoring the timescale precision.
//! - 26b: a strong-1 wire must print as St1 with %v. hdlsim prints the raw
//!   specifier (%vx) — %v is unimplemented and leaks into the output.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_dispfmt/tb_dispfmt.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_dispfmt"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn display_time_format_scales_to_the_timescale_precision() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.lines().any(|l| l.starts_with("T2=5000 ")),
        "%t at 5ns with 1ps precision must print exactly 5000 (got: {:?})\n{}{}",
        stdout.lines().find(|l| l.starts_with("T2=")),
        stdout,
        stderr
    );
}

#[test]
fn display_strength_format_prints_the_wire_strength() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("V1=St1"),
        "%v of a strong-1 wire must print St1\n{}{}",
        stdout,
        stderr
    );
}
