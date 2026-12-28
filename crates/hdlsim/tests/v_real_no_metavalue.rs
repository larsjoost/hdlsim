//! A REAL value never carries a metavalue: real'image is always numeric.
//!
//! Rule (IEEE 1076-1993/2008 scalar type semantics): type REAL is a purely
//! numeric scalar type — it has no metavalues. Whatever numeric value an
//! expression produces (including one computed from operands whose bits
//! are unknown), the resulting REAL is a number: real'image of it is a
//! decimal string (never 'x'), and a REAL compares equal to itself. The
//! numeric result of computing from unknown operand bits is
//! implementation-defined, but a metavalue on a REAL is not — there is no
//! such value.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 8 rows passing, 0 errors):
//! - R1img/R2 (variable), R3img/R4 (signal) and R5img (REAL IN port): a
//!   REAL computed from x-carrying record fields must have a numeric
//!   real'image (the printed image must not be 'x') and must compare equal
//!   to itself. hdlsim currently attaches its internal unknown flag to the
//!   REAL itself: real'image prints 'x' and the value compares unequal to
//!   itself.
//! - Controls R6 (the same conversion of a fully defined record, value
//!   pinned), R7 (defined-record self-equality) and R8 (integer-to-REAL)
//!   already pass.
//!
//! Census context: a floating-point atan2 unit's debug checker feeds
//! conv_real of an uninitialized float record through REAL signals into a
//! two-argument arctan; under hdlsim the arguments print 'x' and a
//! zero-guard built on REAL equality misfires on every debug sample
//! (36 spurious "ARCTAN(0.0, 0.0) is undetermined" errors), while the
//! reference simulator produces numeric values and reports the zero-sample
//! case exactly once.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_real_no_metavalue/real_no_metavalue.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "real_no_metavalue_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn real_from_unknown_operands_has_no_metavalue() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1img=x",
            "a REAL computed from unknown operand bits (variable) must \
             have a numeric real'image, not 'x'",
        ),
        (
            "R3img=x",
            "a REAL signal computed from unknown operand bits must have a \
             numeric real'image, not 'x'",
        ),
        (
            "R5img=x",
            "a REAL through an IN port must have a numeric real'image, \
             not 'x'",
        ),
    ] {
        assert!(
            !stdout.contains(row),
            "a REAL value must never carry a metavalue: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    for (row, why) in [
        (
            "R2=true",
            "a REAL computed from unknown operand bits (variable) must \
             compare equal to itself",
        ),
        (
            "R4=true",
            "a REAL signal computed from unknown operand bits must compare \
             equal to itself",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "a REAL value must never carry a metavalue: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("REAL_NO_METAVALUE_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn real_no_metavalue_controls_pass() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R6=true",
            "the same conversion of a fully defined record (control) must \
             hit the pinned value",
        ),
        (
            "R7=true",
            "a defined-record REAL (control) must compare equal to itself",
        ),
        (
            "R8=true",
            "an integer-to-REAL conversion (control) must be exact",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "real-no-metavalue control row must hold: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}
