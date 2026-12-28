//! Procedure formals of scalar type keep their declared kind in the call
//! frame (VHDL LRM 1076 §2.1.1, §2.3.1.1).
//!
//! Rule: an OUT REAL formal receives real values, and an INOUT INTEGER
//! formal round-trips integers, regardless of the surrounding design's
//! signal kinds — the frame path types an assignment target from the
//! slot's own value, not from the unrelated flat signal sharing the small
//! slot index.
//!
//! Defect (fixed by this change): the frame path resolved an assignment
//! target's type from `flat.signals[slot]`, so an OUT REAL formal whose
//! slot collided with an integer-kind signal was converted real→integer
//! bits (5.5 read back as a subnormal ~e-323) and zero-delay re-invocation
//! loops never terminated (the reported unit-test bench delta-cycle stop).

use std::path::PathBuf;
use std::process::Command;

fn run_top(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_proc_out_real/proc_out_real.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn proc_out_real_rows() {
    let (stdout, stderr) = run_top("proc_out_real_probe");
    for row in [
        "R1: 8 1.200000e+01",  // inout integer 8, out real 1.5*8
        "R2: 15 2.250000e+01", // inout integer 15, out real 22.5
        "R3: 22 3.300000e+01", // inout integer 22, out real 33.0
        "R4: 4.350000e+01",    // the same body through a real signal actual
    ] {
        assert!(
            stdout.contains(row),
            "procedure formals must keep their declared kind\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
