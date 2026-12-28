//! A subprogram-local array keeps its own recorded index direction.
//!
//! Rule (IEEE 1076-2008 5.2.1 / 7.2.1): an array object's elements are
//! addressed by its own index range. The lowerer records each object's
//! (low, ascending) shape at its declaration; a direction recorded for a
//! different object that reused the same lowered slot id — here the
//! entity's descending vector port, five slots up — must not survive into
//! the fresh object's shape and mirror its element addressing.
//!
//! Reference = Questa 2021.4 on the same fixture (R0-R3 = 1,2,3,4, V0=1,
//! 0 errors). Under hdlsim before the fix, the stale `(low, descending)`
//! entry from the port silenced the function local's own ascending
//! recording, so element i of the 4x8 array landed where element 3-i
//! belongs — both in the constant's folded image and in the runtime copy.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_fnlocal_dir_stale/fnlocal_dir_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "fnlocal_dir_tb"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn fnlocal_array_elements_keep_declaration_order() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R0=1",
            "constant row 0 must read back the first element written",
        ),
        (
            "R1=2",
            "constant row 1 must read back the second element written",
        ),
        (
            "R2=3",
            "constant row 2 must read back the third element written",
        ),
        (
            "R3=4",
            "constant row 3 must read back the fourth element written",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "a function-local ascending array must keep its own element \
             order in the folded constant: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("V0=1"),
        "the runtime copy must keep the same element order\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("FNLOCAL_DIR_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
