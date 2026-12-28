//! ieee.math_real completeness: ARCTANH, ROUND and TRUNC must evaluate.
//!
//! Rule (IEEE 1076.2-1996 ieee.math_real): the package declares ARCTANH
//! (inverse hyperbolic tangent, 0.5*ln((1+X)/(1-X)) for |X| < 1), ROUND
//! (half away from zero) and TRUNC (toward zero) alongside ARCTAN, CEIL
//! and LOG2; a simulator must evaluate all of them. Controls: ARCTAN,
//! CEIL and LOG2 already evaluate correctly.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all rows passing):
//! - R1 (ARCTANH(0.5) = 0.5*ln(3)), R2 (odd: ARCTANH(-0.5)) and R3
//!   (ARCTANH(0.0) = 0.0) must evaluate. hdlsim's embedded ieee.math_real
//!   subset does not declare ARCTANH and the call resolves to unknown (X)
//!   at runtime, so every row prints x instead of true.
//! - R4 (ROUND(2.5) = 3.0), R5 (ROUND(-2.5) = -3.0), R6 (TRUNC(2.9) =
//!   2.0) and R7 (TRUNC(-2.9) = -2.0): same silent-X class.
//! - R11 (integer(ARCTANH(0.5)/MATH_PI*(2.0**24)) = 2933489) pins the
//!   elaboration-time composition a design uses to build fixed-point
//!   phase constants from ARCTANH.
//! - R8 (ARCTAN), R9 (CEIL) and R10 (LOG2) are verified-clean controls.
//!
//! Census context: a hyperbolic-CORDIC design builds each pipeline
//! stage's rotation constant as
//! `integer(ARCTANH(1.0/2.0**stage)/MATH_PI*2.0**(width-1+fraction))`.
//! With ARCTANH evaluating to X every stage constant is unknown, the
//! square-root CORDIC datapath diverges from the reference simulator on
//! every sample (the checker reports a constant ~800% error), and the
//! design's done/ok handshake never completes. Circular-mode designs
//! (ARCTAN path) are unaffected — consistent with the census split.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_math_real_comp/math_real_comp.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "math_real_comp"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn math_real_arctanh_evaluates() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1=true",
            "ARCTANH(0.5) must equal 0.5*ln(3) = 0.5493061443340548",
        ),
        (
            "R2=true",
            "ARCTANH is odd: ARCTANH(-0.5) = -0.5493061443340548",
        ),
        ("R3=true", "ARCTANH(0.0) must be 0.0"),
    ] {
        assert!(
            stdout.contains(row),
            "ieee.math_real ARCTANH must evaluate: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}

#[test]
fn math_real_round_rounds_half_away_from_zero() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        ("R4=true", "ROUND(2.5) = 3.0 (half away from zero)"),
        ("R5=true", "ROUND(-2.5) = -3.0 (half away from zero)"),
    ] {
        assert!(
            stdout.contains(row),
            "ieee.math_real ROUND must evaluate: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}

#[test]
fn math_real_trunc_truncates_toward_zero() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        ("R6=true", "TRUNC(2.9) = 2.0 (toward zero)"),
        ("R7=true", "TRUNC(-2.9) = -2.0 (toward zero)"),
    ] {
        assert!(
            stdout.contains(row),
            "ieee.math_real TRUNC must evaluate: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}

#[test]
fn math_real_composed_phase_constant_evaluates() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R11=true"),
        "an elaboration-time fixed-point constant built from ARCTANH \
         (integer(ARCTANH(0.5)/MATH_PI*(2.0**24))) must evaluate to \
         2933489\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn math_real_controls_stay_clean() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R8=true",
            "control: ARCTAN(0.5) = 0.4636476090008061 already evaluates",
        ),
        ("R9=true", "control: CEIL(-2.1) = -2.0 already evaluates"),
        ("R10=true", "control: LOG2(8.0) = 3.0 already evaluates"),
    ] {
        assert!(stdout.contains(row), "{why}\n{}{}", stdout, stderr);
    }
    assert!(
        stdout.contains("MATH_COMP_DONE"),
        "the probe process must run to completion\n{}{}",
        stdout,
        stderr
    );
}
