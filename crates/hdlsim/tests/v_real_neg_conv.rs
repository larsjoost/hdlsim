//! A real type conversion (integer -> real) must convert the integer
//! value, not the operand's raw bit pattern.
//!
//! Rule (IEEE 1076-1993/2008 std.standard REAL(integer) type
//! conversion): real(expr) converts the current integer value of expr
//! to the mathematically equal real number. A negative value converts
//! to a negative real — never to the unsigned reinterpretation of the
//! operand's storage, and never to raw memory contents.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture, all 6 rows passing, 0 errors):
//! - R1: real(v * 10) with variable v = -1000 evaluates to 2**64 -
//!   10000 (the two's-complement bit pattern read as unsigned) instead
//!   of -1.000000e+04.
//! - R2: real(-100 * 10), a constant expression, evaluates the same
//!   wrong way — the elaboration-time fold uses the same broken
//!   conversion.
//! - Controls R3 (literal), R4 (plain variable), R5 (loop variable),
//!   R6 (positive loop-variable product) pass — the defect is specific
//!   to converting a negative value that is not a plain name.
//!
//! Census context: tb_float_sin drives its sweep with
//! `y <= real(i * G_FREQUENCY) * MATH_PI / real(C_NUMBER_OF_TESTS/2)`;
//! every negative sweep value evaluates to the same garbage, collapsing
//! the phase input and firing the sin/cos/taylor-family residual
//! asserts on a corrupted drive.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_real_neg_conv/real_neg_conv.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "real_neg_conv_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const RED_ROWS: [(&str, &str); 2] = [
    (
        "R1: -1.000000e+04",
        "real(v * 10) with v = -1000 must convert the integer value, not \
         the two's-complement bit pattern",
    ),
    (
        "R2: -1.000000e+03",
        "real(-100 * 10), a constant expression, must convert the \
         negative integer value",
    ),
];

#[test]
fn real_neg_conv_converts_values() {
    let (stdout, stderr) = run_tb();
    for (row, why) in RED_ROWS {
        assert!(
            stdout.contains(row),
            "real conversion of a negative expression must return the \
             negative real value: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("REAL_NEG_CONV_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn real_neg_conv_controls_pass() {
    let (stdout, stderr) = run_tb();
    for row in [
        "R3: -1.000000e+03",
        "R4: -1.000000e+03",
        "R5: -1.000000e+02",
        "R6: 1.010000e+03",
    ] {
        assert!(
            stdout.contains(row),
            "control row {row} must pass\n{stdout}{stderr}"
        );
    }
}
