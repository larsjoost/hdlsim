//! Signed integer division and remainder must divide the signed
//! reading of the operands in both engines. The runtime eval and the
//! lowering-time const-eval both fell through to the unsigned u64
//! binop, so -123/6 folded to (2^32-123)/6 = 715827862 — the design's
//! divider testbench reference math computed unsigned quotients for
//! negative dividends and every signed sample failed.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn signed_integer_division_and_rem() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_intdiv_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_intdiv"])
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
        stdout.contains("PASS: signed integer division"),
        "{}",
        stdout
    );
}
