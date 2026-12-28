//! Regression test for record operator overloads: the operand's type mark
//! must pick the overload even when a scalar record and an array of that
//! record have the same bit width, real record fields must decode as
//! IEEE-754 through variables, formals, and constants, and `real **
//! integer` must evaluate instead of returning X. Also covers the
//! stale-shape guard: a subprogram's local records must not leak their
//! type into objects lowered after it in the same module.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn record_overloads_dispatch_by_type_mark() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_record_op_dispatch_tb.vhd");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_record_op",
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
    assert!(
        stdout.contains("PASS: record operator dispatch"),
        "{}",
        stdout
    );
    assert!(!stderr.contains("assertion failed"), "{}", stderr);
}
