//! conv_integer over a signed-typed operand must sign-extend in every
//! context. Inside a function body the operand is a frame slot whose
//! flags carry no type metadata, so the ToInt conversion read the
//! two's-complement bits unsigned — a 10-bit signed -107 decoded as +917
//! (the design's multi_phase census family: every negative phase became
//! 2*pi - |phase|). The lowering now wraps the operand in the Signed
//! marker at the call site when its type mark is signed.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn conv_integer_sign_extends_signed_operands() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_convint_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_convint"])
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
    // The CORDIC shape: MATH_PI * (-107) / 512 over a signed formal.
    assert!(
        stdout.contains("formal=-6.565438e-01"),
        "conv_integer over a signed formal must sign-extend: {}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("callret=-107"),
        "conv_integer over a call returning signed must sign-extend: {}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("const=-107"),
        "conv_integer over a signed constant must sign-extend: {}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("var=-107"),
        "conv_integer over a signed process variable must sign-extend: {}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("uns=917"),
        "the unsigned control must keep reading unsigned: {}{}",
        stdout,
        stderr
    );
}
