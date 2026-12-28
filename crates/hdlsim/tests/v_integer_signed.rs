//! `integer` is a signed 32-bit type (Verilog LRM 3.5/4.2.2): in a
//! relational comparison where ALL operands are signed (integer vs
//! decimal literal), the comparison is signed, so -1 < 2 is true. When
//! ANY operand is unsigned (reg), the comparison is unsigned, so
//! (-1) < 4'b1111 is false at 32-bit width.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: lt=1, mix=0): the
//! kernel treats `integer` as unsigned — lt comes out 0.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn integer_is_signed_until_an_unsigned_operand_makes_it_unsigned() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_integer_signed/tb_vint.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_vint"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("lt=1"),
        "the all-signed comparison -1 < 2 must be true\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("mix=0"),
        "the mixed comparison -1 < 4'b1111 must be unsigned, hence false\n{}{}",
        stdout,
        stderr
    );
}
