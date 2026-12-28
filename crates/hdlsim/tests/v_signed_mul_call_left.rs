//! Signed multiply must honor the left operand's signedness when its
//! value comes from a user-declared function return or a record field.
//!
//! Rule (ieee.std_logic_arith / LRM operator semantics): for the "*"
//! (L, R : signed) RETURN signed overload, both operands are SIGNED
//! values; the product is the two's-complement product regardless of how
//! the operand expressions are written — variable name, user-declared
//! function call, or a multiply inside an operator overload reading
//! record fields. The middle slice of the 2N-bit product equals (L*R)
//! shifted.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all rows passing):
//! - R4 (a wrapper function returning conv_signed(-0.9...), times a
//!   variable) and R5 (a fixed-point phase chain built from
//!   call-expression operands, middle slice, inverse scaling): hdlsim
//!   multiplies the LEFT operand's bit pattern as if unsigned, yielding
//!   +1437404 / +2.691590e-01 in the middle slice instead of -240316 /
//!   -4.500002e-02.
//! - R8 (the census shape): a record-overload multiply whose body
//!   computes l.data * r.data on record-formal fields fails the same
//!   way, so every negative phase product in a design using this
//!   idiom is corrupted.
//! - Controls: R1 (variable times variable), R2 (a builtin conv_signed
//!   call on the left — the builtin conversion path is clean), R3 (a
//!   user call on the RIGHT), R6 (the same phase chain via variables)
//!   and R7 (the positive phase chain) already pass.
//!
//! Census context: a design's fixed-point phase multiply (float-phase
//! record "*" overload) computes the 2N-bit product from record-formal
//! fields and slices the middle N bits; negative phase operands get the
//! unsigned bit-pattern product, so 9 of 21 checker rows fail with the
//! result shifted by a full turn (+2*pi) while the reference simulator
//! passes the same testbench with zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_signed_mul_call_left/call_left_mul.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "call_left_mul"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn signed_mul_call_left_operand_honors_signedness() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R4=true",
            "a signed multiply with a user-declared function call as the \
             left operand must produce the two's-complement product \
             (middle slice -240316), not the unsigned bit-pattern product \
             (+1437404)",
        ),
        (
            "R5=true",
            "a fixed-point phase chain with call-expression operands must \
             yield -4.5e-2, not +2.69e-01 (a full-turn shift)",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "signed multiply must honor the left operand's signedness \
             when it comes from a function return: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}

#[test]
fn signed_mul_inside_record_overload_honors_signedness() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R8=true"),
        "a record-overload multiply computing l.data * r.data on record \
         formal fields must produce the two's-complement product (the \
         census shape)\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn signed_mul_call_left_controls_stay_clean() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        ("R1=true", "control: variable times variable already works"),
        (
            "R2=true",
            "control: a builtin conv_signed call on the left already works",
        ),
        ("R3=true", "control: a user call on the right already works"),
        (
            "R6=true",
            "control: the same phase chain via variables already works",
        ),
        ("R7=true", "control: the positive phase chain already works"),
    ] {
        assert!(stdout.contains(row), "{why}\n{}{}", stdout, stderr);
    }
    assert!(
        stdout.contains("CALL_LEFT_MUL_DONE"),
        "the probe process must run to completion\n{}{}",
        stdout,
        stderr
    );
}
