//! A unary operator overload over a record-returning call must lower as a
//! call of the overload. With no return-type resolution for a call
//! operand, the operator stayed the kernel's predefined unary op, which
//! negates the packed record bits and has no VHDL meaning.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn unary_minus_over_record_returning_call_dispatches_overload() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_recop_call_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_recop"])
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
        stdout.contains("PASS: unary minus over record-returning call"),
        "{}",
        stdout
    );
}
