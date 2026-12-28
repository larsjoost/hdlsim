//! A record-typed value out of a library-package function call carries
//! its type for the operations that consume it: the overloads of the
//! callee are first filtered by the actuals' type marks (LRM 12.5.2
//! feasibility) before the call's return type is read, and a selected
//! name on a call result is the selected field of the result (LRM 8.6).
//!
//! Reference (Questa 2021.4, `vsim -c` on the mcx-probe equivalents,
//! all rows identical, 0 errors; this fixture uses the builtin
//! ieee.math_complex, whose EXP computes cos(pi/2) as 6.123234e-18):
//! R1_SEL=5.403023e-01, R2_MUL=5.403023e-02,8.414710e-02,
//! R3_AGG0=1.000000e-01,0.000000e+00, R3_AGGI=6.123234e-18,1.000000e-01,
//! R4_CONCUR=1.000000e-01,0.000000e+00, DONE.
//!
//! Regressed (an unfiltered multi-return callee refused the pick, so a
//! field select of the result lowered to the unknown-value placeholder
//! and a record operator over the result lowered as a native operator
//! over the packed record bits):
//! R1_SEL=x, R2_MUL=0.0,-1.359713e+185 (record-bit garbage),
//! R3_AGG0=0.0,0.0, R3_AGGI=0.0,-1.359713e+185, R4_CONCUR=0.0,0.0.

use std::path::PathBuf;
use std::process::Command;

fn run_top(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_call_result_ops/call_result_ops.vhd");
    // Run from the workspace root: keeps the parse cache in one place for
    // all fixture tests. (A 2026-12-16 cwd-dependent builtin-library quirk
    // that once required this no longer reproduces — see note #49 item 3.)
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn call_result_record_ops_carry_type() {
    let (stdout, stderr) = run_top("call_result_ops_probe");
    for row in [
        "R1_SEL=5.403023e-01",                 // exp(z).re is a field, not x
        "R2_MUL=5.403023e-02,8.414710e-02",    // 0.1 * exp(z) scales both fields
        "R3_AGG0=1.000000e-01,0.000000e+00",   // exp(0j) = 1
        "R3_AGGI=6.123234e-18,1.000000e-01",   // aggregate actual keeps its mark
        "R4_CONCUR=1.000000e-01,0.000000e+00", // concurrent form settles equal
    ] {
        assert!(
            stdout.contains(row),
            "library-call record results must keep their type through operators and selects ({row})\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("R_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
