//! Overloads that differ only in return type must both be registered and
//! dispatched by the context's required type (VHDL LRM 2.3 / 10.5).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: I=42, R=8): the
//! function registry keeps only one same-name/same-arity overload, so the
//! integer body answers the real-variable context and scale(4) yields 8
//! (integer) instead of 2.0 (real) — the current kernel prints R=32.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn return_type_only_overloads_dispatch_by_context() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_retovl/tb_retovl.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_retovl"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("I=42"),
        "the integer overload must answer the integer context\n{}{}",
        stdout,
        stderr
    );
    // scale(4) in a real context is 2.0; scaled by 4 for the report -> 8.
    assert!(
        stdout.contains("R=8"),
        "the real overload must answer the real context\n{}{}",
        stdout,
        stderr
    );
}
