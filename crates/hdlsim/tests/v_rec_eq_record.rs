//! Record-type equality must compare element values, not collapse to a
//! constant result.
//!
//! Rule (IEEE 1076-1993/2008, relational operators on composite types):
//! the implicitly declared "=" for a record type returns true only when
//! ALL corresponding elements are equal, and "/=" is its complement. A
//! record whose second element differs must compare unequal — the
//! result must never depend on whether an operand is written as a name
//! (variable or constant) or as a literal aggregate.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture, all rows passing, 0 errors):
//! - EQ1: `p_j(0.0, 1.0) = origin(0.0, 0.0)` evaluates to true — the
//!   differing second element is ignored.
//! - AGG1: an aggregate operand compares the same wrong way.
//! - EQI: `p_i(1.0, 0.0) = origin` also evaluates to true — a
//!   differing first element is ignored just the same.
//! - EQV: two distinct variable records compare equal.
//! - NEQ: `/=` returns false for records that differ.
//! - Controls EQ0 (equal records), AA (aggregate operand), CC
//!   (constant with itself), INT1 (integer-element records) pass — the
//!   defect is specific to real-element records compared against a
//!   name operand.
//!
//! Census context: a downstream IEEE math_complex EXP computes
//! (1.0, 0.0) for every argument because its first special case
//! (`if Z = MATH_CZERO`) matches every Z; a DFT-style checker built on
//! that EXP sees a flat spectrum.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_rec_eq_record/record_eq_probe.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "record_eq_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const RED_ROWS: [(&str, &str); 5] = [
    (
        "EQ1: false",
        "a real-element record differing in the second element must \
         compare unequal to the zero record",
    ),
    (
        "AGG1: false",
        "an aggregate record operand must compare by value",
    ),
    (
        "EQI: false",
        "a real-element record differing in the FIRST element must also \
         compare unequal",
    ),
    (
        "EQV: false",
        "two distinct variable records must compare unequal",
    ),
    (
        "NEQ: true",
        "/= must be the complement of = for records that differ",
    ),
];

#[test]
fn record_eq_compares_element_values() {
    let (stdout, stderr) = run_tb();
    for (row, why) in RED_ROWS {
        assert!(
            stdout.contains(row),
            "record equality must compare element values: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("RECORD_EQ_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn record_eq_controls_pass() {
    let (stdout, stderr) = run_tb();
    for row in [
        "EQ0: true",
        "EQI: false",
        "AA: true",
        "CC: true",
        "INT1: false",
    ] {
        assert!(
            stdout.contains(row),
            "control row {row} must pass\n{stdout}{stderr}"
        );
    }
}
