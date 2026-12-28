//! conv_integer on a record field of subtype signed must read the field
//! as signed.
//!
//! Rule (ieee.std_logic_arith): conv_integer of a signed value returns its
//! two's-complement integer. A record field whose subtype is signed is
//! such a value, and the selected name's subtype must be honored when the
//! field is the conversion's argument — any range direction, any
//! assignment form; a subtype qualification at the call site must not be
//! needed to recover the sign.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! - FULL_INT, SLICE_INT and QUAL_INT must all be -202. hdlsim converts
//!   the field's bits as unsigned (3894 = 2^12 - 202): the sign is lost
//!   at the subprogram call for a record-field selected name.
//! - COPY_INT = -202 is the verified-clean control: the stored value is
//!   correct (copying the field to a plain signed variable reads back
//!   signed), so the defect is in the argument typing of the selected
//!   name at the call, not in assignment or storage.
//!
//! Census context: a design's fixed-point taylor-series package reads a
//! small negative fixed-point value through exactly this shape
//! (conv_integer of a record's signed field) and gets the unsigned
//! reading; the wrong operand feeds a fixed-point multiply self-check
//! whose assert (severity failure) aborts the design census partway
//! through its sweep. The reference simulator passes the same sweep.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_signed_field_conv/tb_signed_field_conv.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_signed_field_conv"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn conv_integer_of_full_assigned_signed_record_field_returns_twos_complement() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("FULL_INT=-202"),
        "conv_integer of a full-assigned signed record field must return \
         the two's-complement value -202\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn conv_integer_of_slice_assigned_signed_record_field_returns_twos_complement() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("SLICE_INT=-202"),
        "conv_integer of a slice-assigned signed record field must return \
         the two's-complement value -202\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn conv_integer_of_subtype_qualified_signed_record_field_returns_twos_complement() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("QUAL_INT=-202"),
        "a subtype qualification at the call must not be needed to recover \
         the sign: QUAL_INT must be -202\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn conv_integer_after_copying_field_to_plain_variable_returns_twos_complement() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("COPY_INT=-202"),
        "control: the stored value must read back signed through a plain \
         variable\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("CONV_MATRIX_DONE"),
        "the matrix process must run to completion\n{}{}",
        stdout,
        stderr
    );
}
