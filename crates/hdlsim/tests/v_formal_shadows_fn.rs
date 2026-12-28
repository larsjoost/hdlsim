//! A subprogram formal hides a use-clause-visible homograph function
//! (LRM 10.3): `arg(i)` inside a subprogram whose formal is `arg` is the
//! formal's indexed read even when `ieee.math_complex`'s ARG is in scope.
//!
//! Reference (Questa 2021.4, `vsim -c` on this exact fixture):
//! R1: 5.000000e+00, R2: 1.000000e+00, R3: 2.236068e-16, R4: 0.000000e+00,
//! R5: 5.000000e+00, R6: 1.000000e+00, R7: 9.272952e-01, DONE — 0 errors.
//!
//! Regressed (dispatch lowered the indexed formal read as a call to the
//! visible ARG function with the index as its argument):
//! R1: 0.000000e+00, R2: 1.570796e+00, R3: 1.570796e+00, R4: 1.570796e+00.

use std::path::PathBuf;
use std::process::Command;

fn run_top(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_formal_shadows_fn/formal_shadows_fn.vhd");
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
fn formal_shadows_homograph_function() {
    let (stdout, stderr) = run_top("formal_shadows_fn_probe");
    for row in [
        "R1: 5.000000e+00", // |3+j4| through the shadowed name
        "R2: 1.000000e+00", // |j|
        "R3: 2.236068e-16", // tiny magnitude, no pi/2 pollution
        "R4: 0.000000e+00", // zero magnitude
        "R5: 5.000000e+00", // control formal, same magnitude
        "R6: 1.000000e+00", // control formal, |j|
        "R7: 9.272952e-01", // ARG(3+j4) stays callable
    ] {
        assert!(
            stdout.contains(row),
            "indexed formal read must not dispatch to the homograph function ({row})\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("FORMAL_SHADOWS_FN_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
