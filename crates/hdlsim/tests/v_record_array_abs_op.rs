//! Unary `abs` over a record array with a selected-name type mark must
//! resolve to the visible array overload.
//!
//! Rule (LRM 1076 6.6, 8.7): operator overloads are selected by the
//! operand's type; `work.pkg.mark` names the same declared type as the
//! bare `mark`. hdlsim compared formal/actual type marks by exact
//! string, the selected-name operand missed every overload, and the
//! kernel's flat bitwise Abs ran over the packed record bits — garbage.
//! The runtime's formal/actual compare now matches by bare segment.
//!
//! Reference (Questa 2021.4): array abs = (1.5, 2.236068), element
//! abs = 2.236068.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_record_array_abs_op/mag_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "mag_tb",
            "--max-time",
            "10us",
            "--max-wall",
            "60s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn abs_over_selected_name_record_array_picks_the_array_overload() {
    let (stdout, stderr) = run_tb();
    let expected = "ABS_ARR=(1.500000e+00,2.236068e+00)";
    assert!(
        stdout.contains(expected),
        "a unary abs over a selected-name record array must bind the \
         array overload, not the flat kernel op\nexpected substring: \
         {expected}\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn abs_over_record_array_element_picks_the_element_overload() {
    let (stdout, stderr) = run_tb();
    let expected = "ABS_ELEM=2.236068e+00";
    assert!(
        stdout.contains(expected),
        "control: abs over a single record element must keep binding the \
         element overload\nexpected substring: {expected}\n{}{}",
        stdout,
        stderr
    );
}
