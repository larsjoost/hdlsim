//! A scalar operator over a scalar-returning call keeps the predefined
//! operator. When the call-operand return-type arm answered with any
//! callee return mark, `1.0 / real(2)` with a user "/"(real, real)
//! overload visible dispatched the user overload instead of the
//! predefined division — a user real-math overload hijacked every
//! scalar operation over a call operand.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn scalar_division_over_scalar_returning_call_keeps_predefined_op() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_scalop_call_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_scalop"])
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
        stdout.contains("PASS: scalar division over scalar-returning call"),
        "{}",
        stdout
    );
}
