//! A record-returning conversion operand of a unary operator must
//! dispatch to the record-taking overload even when a competing
//! same-name/same-arity conversion sits in the function registry.
//!
//! The registry holds every compiled package's functions under the bare
//! name, so a second package's `to_vec` (returning a different record)
//! makes the testbench's `to_vec` call return-type-ambiguous. That
//! ambiguity used to leave the ABS operand's type unresolved, and the
//! lowering fell through to the predefined absolute-value operator on
//! the packed record bits — the low 64-bit field read as an integer
//! (at design census scale: a complex read as a same-width float, the
//! rms reference chain saturating at 2^62). The fix pins the operand's
//! type to the one candidate return mark that a bodied unary taker of
//! the operator accepts and registers the operator specialization.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn unary_op_on_type_ambiguous_call_operand_binds_record_overload() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_unaryamb",
            "-L",
            &format!("unaryamb_lib={}", dir.display()),
        ])
        .arg(dir.join("vhdl_unaryamb_tb.vhd"))
        .arg(dir.join("unaryamb_ctx.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "expected exit 0\n{}{}",
        stdout,
        stderr
    );
    // The record "abs" overload's value: |(3.0, 4.0)| = 5. The
    // predefined operator on packed bits would print a huge integer.
    assert!(
        stdout.contains("ampl=5"),
        "the record overload's value must reach the testbench\n{}{}",
        stdout,
        stderr
    );
}
