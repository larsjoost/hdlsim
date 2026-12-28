//! Shift functions on a SIGNED operand must be arithmetic (sign-fill) and
//! range-direction agnostic.
//!
//! Rule (Synopsys ieee.std_logic_arith): SHR(ARG : SIGNED; COUNT : UNSIGNED)
//! shifts the element sequence right, replicating the leftmost (sign)
//! element into the vacated positions — an arithmetic shift, regardless of
//! whether the operand's range is TO or DOWNTO. Vendor math packages expose
//! this through delegating (signed, integer) wrappers whose body calls the
//! (signed, unsigned-count) overload. Rule (IEEE 1076.3 ieee.numeric_std):
//! SHIFT_RIGHT(ARG : SIGNED; COUNT : NATURAL) is likewise arithmetic.
//! Controls: SHR of an UNSIGNED operand is logical (zero fill), and SHL of
//! a SIGNED operand zero-fills on the right, dropping bits shifted out.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all rows passing):
//! - R1 (delegate, downto operand), R2 (delegate, upto operand) and R3
//!   (numeric_std SHIFT_RIGHT) must all be -31 (-124 >> 2 with sign fill).
//!   hdlsim folds these calls to a logical shift: R1/R3 read 97
//!   (zero-filled), and the upto-direction R2 reads -244 (the zero-filled
//!   sequence returned in reversed element order).
//! - R4 = 97 (388 >> 2, unsigned control) and R5 = 16 (signed left shift,
//!   bits shifted out dropped) are verified-clean controls: only the
//!   signed right-shift semantics are wrong.
//!
//! Census context: a design's fixed-point scaling stage divides by powers
//! of two through exactly this delegating SHR shape over an upto-direction
//! signed vector; the logical shift destroys the sign of its negative
//! fixed-point values, two different input axes collapse to the same
//! output, a saturating clamp then pins both axes at the same maximum, and
//! the design's result checker reports ~1000% errors on every result. The
//! reference simulator passes the same sweep.

use std::path::PathBuf;
use std::process::Command;

fn run_tb(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_signed_shift_arith/shr_matrix.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn vendor_shr_delegate_on_downto_signed_shifts_arithmetically() {
    let (stdout, stderr) = run_tb("shr_signed_downto");
    assert!(
        stdout.contains("R1=-31"),
        "vendor SHR via the (signed, integer) delegate must arithmetic-shift \
         a downto signed: -124 >> 2 = -31\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn vendor_shr_delegate_on_upto_signed_shifts_arithmetically() {
    let (stdout, stderr) = run_tb("shr_signed_upto");
    assert!(
        stdout.contains("R2=-31"),
        "vendor SHR via the (signed, integer) delegate must arithmetic-shift \
         an upto signed by element sequence: -124 >> 2 = -31\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn numeric_std_shift_right_on_signed_shifts_arithmetically() {
    let (stdout, stderr) = run_tb("shr_signed_numeric_std");
    assert!(
        stdout.contains("R3=-31"),
        "numeric_std SHIFT_RIGHT of a signed operand must arithmetic-shift: \
         -124 >> 2 = -31\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn vendor_shr_on_unsigned_stays_logical() {
    let (stdout, stderr) = run_tb("shr_signed_downto");
    assert!(
        stdout.contains("R4=97"),
        "control: SHR of an unsigned operand must stay logical (388 >> 2 = \
         97)\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn vendor_shl_on_signed_zero_fills_and_drops_overflow() {
    let (stdout, stderr) = run_tb("shr_signed_downto");
    assert!(
        stdout.contains("R5=16"),
        "control: SHL of a signed operand zero-fills on the right and drops \
         bits shifted out (-124 << 2 truncated to 9 bits = 16)\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("SHIFT_MATRIX_DONE"),
        "the matrix process must run to completion\n{}{}",
        stdout,
        stderr
    );
}
