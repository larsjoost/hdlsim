//! A record-typed infix operator must dispatch its overload even when a
//! same-name conversion in another package makes the global function
//! registry return-type-ambiguous; the operands' record type may not be
//! lost to the predefined operator on the packed record bits.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: OKX=true, OKY=true):
//! with a second package's same-name/same-arity conversion in the
//! registry, the kernel lowers "+" to the native operator over the packed
//! record — the comparisons come back 'x'.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn record_infix_dispatches_through_registry_ambiguity() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_infixamb/tb_infixamb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_infixamb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for expect in ["OKX=true", "OKY=true"] {
        assert!(
            stdout.contains(expect),
            "the record '+' overload must produce (3.0, -3.0) ({})\n{}{}",
            expect,
            stdout,
            stderr
        );
    }
}
