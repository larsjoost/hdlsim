//! Regression test for real exponentiation: `real ** integer` must
//! evaluate as IEEE-754 exponentiation through the kernel's real
//! expression path — an X there poisons every downstream real result
//! (a division chain, e.g. a mantissa normalization, stays X). The
//! constant-initializer fold of real `**` is covered separately by
//! `vhdl_real_pow.rs`; this covers the runtime operator.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn real_base_integer_exponent_evaluates() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_real_exp_op_tb.vhd");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_real_exp_op",
            "--max-time",
            "100ns",
        ])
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
    assert!(stdout.contains("PASS: real exponentiation"), "{}", stdout);
    assert!(!stderr.contains("assertion failed"), "{}", stderr);
}
