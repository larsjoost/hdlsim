//! Right shifts of a vector wider than 64 bits must shift the full
//! element sequence.
//!
//! Rule (IEEE 1076.3 ieee.numeric_std): SHIFT_RIGHT(ARG, COUNT) yields,
//! for every element index i of the (direction-agnostic) element
//! sequence: the first COUNT elements are a copy of ARG's leftmost
//! element, and the remaining elements are a copy of ARG shifted COUNT
//! positions toward 'right — for ANY operand width, SIGNED (arithmetic,
//! sign fill) or UNSIGNED (logical, zero fill), either range direction.
//! Rule (IEEE 1076-2008): the infix `sra` operator on a signed vector is
//! the same arithmetic shift.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! every row true):
//! - W1 (numeric_std SHIFT_RIGHT of a 97-bit ascending signed), W2 (the
//!   same on a 97-bit descending signed), W3 (`sra` on a 97-bit signed),
//!   W4 (numeric_std SHIFT_RIGHT of a 97-bit unsigned — a LOGICAL shift)
//!   and W5 (the minimal width: SHIFT_RIGHT of a 65-bit unsigned) must
//!   all print true: the vacated elements are filled per the operator's
//!   rule and every other element slides exactly COUNT positions.  On
//!   hdlsim every row prints false: for vectors wider than 64 bits the
//!   right shift loses the elements that slide across the 64-bit payload
//!   boundary (W4/W5 first mismatch at the slide head, element 2) and
//!   the arithmetic forms misfill the vacated elements (W1 first
//!   mismatch at element 0).  Widths 66/72/80/88/92/96 were probed and
//!   fail identically.
//! - C1 (SHIFT_RIGHT of a 64-bit unsigned) is a verified-clean control:
//!   the widest width hdlsim shifts correctly.  A 65-bit SIGNED
//!   arithmetic row was also probed and is clean — the defect is
//!   width- and op-path-dependent, so the fixer must re-run the whole
//!   matrix, not just one shape.
//!
//! Census context: a design's fixed-point record paths shift 97-bit
//! signed values (a CORDIC shift-add stage chain and a Goldschmidt
//! reciprocal's rescaling).  Once the signed right-shift fold became
//! arithmetic (the EXPECTED-RED shift spec's fixer), those paths stopped
//! exercising the (equally wrong but differently shaped) logical fold
//! and started hitting this broken wide shift: the CORDIC checker family
//! keeps its ~10x amplitude collapse, and the Goldschmidt reciprocal's
//! internal multiply now overflows to zero where the reference simulator
//! converges.
//!
//! Adjacent finding (verified during the differential, not a red row
//! here): hdlsim accepts a 90-element qualified string literal against a
//! 97-bit subtype; the reference simulator rejects it (vcom-1272 length
//! mismatch).  A length-check defect for the fixer's worklist.

use std::path::PathBuf;
use std::process::Command;

fn run_tb(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_signed_shift_wide_arith/wide_sar_matrix.vhd");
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
fn numeric_std_shift_right_shifts_a_97bit_ascending_signed() {
    let (stdout, stderr) = run_tb("wide_sar_ascending_97");
    assert!(
        stdout.contains("W1=true"),
        "arithmetic right shift of a 97-bit ascending signed must sign-fill \
         the vacated elements and slide the rest\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn numeric_std_shift_right_shifts_a_97bit_descending_signed() {
    let (stdout, stderr) = run_tb("wide_sar_descending_97");
    assert!(
        stdout.contains("W2=true"),
        "arithmetic right shift of a 97-bit descending signed must sign-fill \
         at the top indices and slide the rest\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn sra_operator_shifts_a_97bit_signed() {
    let (stdout, stderr) = run_tb("wide_sar_operator_97");
    assert!(
        stdout.contains("W3=true"),
        "the sra operator on a 97-bit signed must sign-fill and slide\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn numeric_std_shift_right_shifts_a_97bit_unsigned() {
    let (stdout, stderr) = run_tb("wide_shr_unsigned_97");
    assert!(
        stdout.contains("W4=true"),
        "logical right shift of a 97-bit unsigned must zero-fill and slide \
         the full element sequence\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn numeric_std_shift_right_shifts_a_65bit_unsigned() {
    let (stdout, stderr) = run_tb("wide_shr_unsigned_65");
    assert!(
        stdout.contains("W5=true"),
        "logical right shift of a 65-bit unsigned (one past a 64-bit \
         payload) must slide across the payload boundary\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn numeric_std_shift_right_shifts_a_64bit_unsigned() {
    let (stdout, stderr) = run_tb("wide_shr_unsigned_64");
    assert!(
        stdout.contains("C1=true"),
        "logical right shift of a 64-bit unsigned must stay correct \
         (verified-clean control)\n{}{}",
        stdout,
        stderr
    );
}
