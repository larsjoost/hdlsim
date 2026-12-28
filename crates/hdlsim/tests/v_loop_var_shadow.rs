//! A record operator overload must not leak its type mark onto an
//! unrelated unit's loop parameter (LRM 1076 §8.9: the loop parameter is
//! a constant of the discrete range's integer type). Architecture-level
//! record objects and loop-parameter slots share one id space; a stale
//! mark at the loop parameter's id made every operator on it lower as a
//! call to the record's same-arity overload instead of the predefined
//! integer arithmetic.
//!
//! Reference (hdlsim with the fix):
//! R1: 2, R2: 1, R3: 0, R4: 3, R5: -1, DONE.
//!
//! Regressed (stale mark on the loop variable, `k - 1` lowered as
//! "-"(k, 1) dispatched to the record body):
//! R1: 0, R2: 0.

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_loop_var_shadow");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "loop_var_shadow_probe"])
        .arg(dir.join("loop_shadow_pkg.vhd"))
        .arg(dir.join("loop_var_shadow.vhd"))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn loop_var_arithmetic_is_predefined_integer_sub() {
    let (stdout, stderr) = run_probe();
    for row in [
        "R1: 2", // "0101": first differing bit at index 2
        "R2: 1", // "1100": first differing bit at index 1
        "R3: 0", // "0000": no differing bit
    ] {
        assert!(
            stdout.contains(row),
            "loop-variable arithmetic must stay the predefined integer operator ({row})\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("R4: 3") && stdout.contains("R5: -1"),
        "the record overload must keep answering its own type\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("LOOP_VAR_SHADOW_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
