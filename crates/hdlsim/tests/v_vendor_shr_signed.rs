//! Vendor `SHR`/`SHL` on a `signed` operand is an arithmetic shift
//! (ieee.std_logic_arith's `SHR(SIGNED, UNSIGNED)` sign-fills; only the
//! `unsigned` overload zero-fills). The lowerer folds a `shr(vec, n)`
//! call to a plain shift, and its signedness probe only saw marker
//! expressions and per-signal slots — a **record-field select**
//! (`shr(l.data, 1)`, the fixed-point divide idiom on a record's signed
//! field) or a `signed`-typed formal carries no marker, so the fold went
//! logical and silently flipped the sign of every negative operand.
//!
//! shr_rec_field.vhd drives -1.0 and +1.0 (20-bit signed fields 0xC0000
//! and 0x40000) through a math_pkg-shaped delegating `SHR(signed,
//! integer)` overload into `shr(rec.data, 1)` and reports the field. The
//! expected lines are the Questa 2021.4 output for the same design
//! (differential ground truth):
//!
//!   shr(rec.data,1) = -131072
//!   shr(rec.data,1) pos = 131072
//!
//! Regressed (logical fold, sign lost — the field's bits read unsigned
//! and shifted):
//!   shr(rec.data,1) = 458752

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vendor_shr_signed/shr_rec_field.vhd");
    // Run from the workspace root: keeps the parse cache in one place
    // for all fixture tests.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "shr_rec_field"])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    // Report notes land on stdout; diagnostics on stderr.
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn shr_on_a_signed_record_field_sign_fills() {
    let (stdout, _stderr) = run_probe();
    let expected = "shr(rec.data,1) = -131072";
    assert!(
        stdout.contains(expected),
        "vendor SHR on a signed record field must sign-fill\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}

#[test]
fn shr_on_a_signed_record_field_keeps_a_positive_operand() {
    // The arithmetic fold must not change positive operands: +0.5 >> 1
    // stays +131072 under both folds.
    let (stdout, _stderr) = run_probe();
    let expected = "shr(rec.data,1) pos = 131072";
    assert!(
        stdout.contains(expected),
        "vendor SHR on a positive signed record field is unchanged\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}
