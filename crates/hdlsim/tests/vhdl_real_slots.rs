//! Regression test for real-typed subprogram slots and array-return reads:
//! record-return fields, record-typed local variables, unary record
//! operator overloads, qualified positional array aggregates, and
//! array-of-real returns (whole-array variable copy, element read,
//! postfix index over zero-formal and one-formal calls) must decode as
//! IEEE-754 instead of raw bit patterns.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn real_slots_and_array_returns_decode() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_real_slots_tb.vhd");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_real_slots",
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
    for pass in [
        "record return fields",
        "record local fields",
        "unary record overload",
        "paren unary record overload",
        "qualified record signal assign",
        "qualified positional aggregate",
        "array return reads",
    ] {
        assert!(
            stdout.contains(&format!("PASS: {pass}")),
            "{pass}: {}",
            stdout
        );
    }
    assert!(!stderr.contains("assertion failed"), "{}", stderr);
}
