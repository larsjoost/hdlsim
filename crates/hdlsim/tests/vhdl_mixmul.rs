//! Mixed signed x unsigned multiply must zero-extend the unsigned operand.
//! The binary evaluator routes to the signed path when either operand is
//! signed; extending both sides reinterprets a set-MSB unsigned value and
//! negates the product.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn mixed_signed_unsigned_multiply_zero_extends() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_mixmul_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_mixmul"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS: mixed signed x unsigned multiply"),
        "{}",
        stdout
    );
}
