//! $signed/$unsigned casts steer the signedness of the enclosing
//! comparison/arithmetic (Verilog LRM 5.1.8 / 6.5.1: a cast changes the
//! expression's signedness).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: u=1, s=0): with
//! p=4'b1001 and q=4'b0110, the unsigned compare is true (9 > 6) but the
//! $signed compare is false (-7 > 6 is not). The kernel ignores the
//! cast's signedness and compares the bit patterns unsigned — s=1.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn signed_cast_changes_comparison_signedness() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_signed_cast/tb_signed_cast.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_signed_cast"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("u=1"),
        "the unsigned compare 1001 > 0110 must be true\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("s=0"),
        "the $signed compare -7 > 6 must be false\n{}{}",
        stdout,
        stderr
    );
}
