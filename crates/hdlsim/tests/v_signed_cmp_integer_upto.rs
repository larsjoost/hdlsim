//! A mixed signed/integer relational must read an upto-directed signed
//! operand correctly.
//!
//! Rule (the LRM relational operators, applied to a signed array whose
//! index direction is TO): a signed(0 to 17) holding the bit pattern for 7
//! encodes the integer 7, so `s > 32767` is FALSE and `s < 32767` is TRUE,
//! regardless of the argument-passing context (a concurrent function call
//! or a process-context call) and regardless of whether the formal the
//! value flows through is unconstrained (adopting the actual's
//! direction) or constrained.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 9 rows passing, 0 errors):
//! - R1-R3 (the census shape): a saturating limiter of the design's
//!   verbatim shape — `conv_limited_signed(conv_external_data(...))` where
//!   the inner function returns an upto-directed signed and the limiter
//!   compares it against integer limits — must track the driven integral
//!   (7, 1007, 2007). hdlsim currently mis-reads the upto-directed operand
//!   as if its bits were reversed (7 -> 229376), so the limiter saturates
//!   on every sample and returns +32767.
//! - R4-R5: a bare mixed comparison helper must return 0 for
//!   `gt(7, 32767)` (hdlsim returns 1).
//! - R6: the inverse relational must return 1 for `lt(7, 32767)`
//!   (hdlsim returns 0).
//! - Controls R7 (a downto-directed formal reads the same bits
//!   correctly), R8 (plain conv_integer of the same value) and R9 (the
//!   comparison on a constant-initialized upto signal) already pass — the
//!   defect is the runtime mixed comparison on an upto-directed operand.
//!
//! Census context: a floating-point CORDIC unit assembles its signed
//! outputs through `conv_limited_signed(conv_external_data(...))`; under
//! hdlsim the limiter saturates on every sample, the cordic x/y outputs
//! freeze at +32767, and the circular-mode testbench fails 8 checks, while
//! the reference simulator's arithmetic is correct.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_signed_cmp_integer_upto/signed_cmp_integer_upto.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "signed_cmp_integer_upto_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn signed_cmp_integer_upto_tracks() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1=true",
            "the design-shaped saturating limiter must track the driven \
             integral instead of saturating",
        ),
        (
            "R4=true",
            "a concurrent-call mixed comparison gt(7, 32767) must be false",
        ),
        (
            "R5=true",
            "a process-call mixed comparison gt(7, 32767) must be false",
        ),
        (
            "R6=true",
            "the inverse mixed comparison lt(7, 32767) must be true",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "a mixed signed/integer relational must read an upto-directed \
             signed operand correctly: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("CMP_INTEGER_UPTO_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn signed_cmp_integer_upto_controls_pass() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R7=true",
            "a downto-directed formal (control) must read the same bits \
             correctly",
        ),
        (
            "R8=true",
            "plain conv_integer of the same value (control) must be correct",
        ),
        (
            "R9=true",
            "the comparison on a constant-initialized upto signal (control) \
             must be correct",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "signed-cmp control row must hold: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}
