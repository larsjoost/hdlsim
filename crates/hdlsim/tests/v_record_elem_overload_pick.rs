//! A record-array element actual into a multi-family overload pool must
//! dispatch on the ELEMENT's type mark.
//!
//! Rule (LRM 1076 5.2.1, 12.5.2): an indexed name of an array-of-records
//! has the element type, so `stage_value(s(1))` binds the element-formal
//! overload even when an array-of-records overload of the same name is
//! visible. hdlsim's call shape bind carried the array mark; the
//! width-only runtime fallback then landed on the array overload and the
//! fields decoded as one wrong-family record — (0.0, 0.0).
//!
//! Reference (Questa 2021.4): the element call picks the element overload
//! (2.0, 1.0); the whole-array call picks the array overload
//! (magnitudes).

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_record_elem_overload_pick/elem_pick_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "elem_pick_tb",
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
fn element_actual_in_multi_family_pool_picks_the_element_overload() {
    let (stdout, stderr) = run_tb();
    let expected = "ELEM_PICK=(2.000000e+00,1.000000e+00)";
    assert!(
        stdout.contains(expected),
        "a record-array element actual must bind the element overload in a \
         multi-family pool\nexpected substring: {expected}\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn whole_array_actual_in_multi_family_pool_picks_the_array_overload() {
    let (stdout, stderr) = run_tb();
    let expected = "ARR_PICK=(1.500000e+00,2.236068e+00)";
    assert!(
        stdout.contains(expected),
        "control: the whole-array actual must keep binding the array \
         overload\nexpected substring: {expected}\n{}{}",
        stdout,
        stderr
    );
}
