//! A folded package constant's value must be exact for every read of it.
//!
//! Rule (IEEE 1076-2008 package/constant semantics): a package constant
//! initialized with a record aggregate has exactly the declared value; a
//! whole-field read, a sliced field read, and a 'length attribute on the
//! field all observe that same value. The presence of a nested
//! array-of-records sibling field must not change any of them.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture:
//! every row passes, exit 0). The assertions here pin the CORRECT
//! semantics and therefore fail under the current hdlsim:
//! - R3: a slice of a string field of a record with a nested array-of-records
//!   sibling reads store bytes instead of the folded value ("Omega123"), so
//!   both the report and the assert go wrong.
//! - R6: 'length of the constant's string field returns an x-marked integer;
//!   integer'image prints "x" instead of "8".
//!
//! Controls R1/R2/R4/R5 pin that whole-field reads, a standalone string
//! constant's slice, and a variable copy of the same field read correctly —
//! only direct slicing of the constant's field is corrupt.
//!
//! Census context: a design parameter package defines register-definition
//! records with long string fields and nested option-record arrays; under
//! hdlsim the derived width constants collapse to 0/garbage and the
//! design's own checkers assert "C_ADDR_WIDTH = 0 is not larger than zero"
//! at t=0, while the same source folds and checks cleanly under the
//! reference simulator.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_const_field_slice/const_field_slice.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "const_field_slice_tb",
            "--no-abort-on-failure",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code(),
    )
}

#[test]
fn const_field_slice_reads_exact_value() {
    let (stdout, stderr, code) = run_tb();
    let combined = format!("{stdout}{stderr}");

    // Controls: the shapes around the defect read correctly.
    assert!(
        stdout.contains("R1: Alpha123"),
        "whole-field read of a simple record's string field must be exact\n{combined}"
    );
    assert!(
        stdout.contains("R2: Delta"),
        "slice of a standalone string constant must be exact\n{combined}"
    );
    assert!(
        stdout.contains("R4: Omega123"),
        "whole-field read of the wide record's string field must be exact\n{combined}"
    );
    assert!(
        stdout.contains("R5: Omega"),
        "a variable copy of the field must slice exactly\n{combined}"
    );

    // RED: the direct slice of the constant's field must read the folded
    // value. hdlsim currently reads store bytes (report prints raw memory,
    // assert fires "R3 wrong").
    assert!(
        stdout.contains("R3: Omega") && !stdout.contains("R3 wrong"),
        "a slice of a constant's string field must read the folded value \
         'Omega123' (reference: Questa 2021.4 passes this row) — hdlsim \
         reads store bytes instead\n{combined}"
    );

    // RED: 'length of the constant's string field must be 8. hdlsim
    // currently returns an x-marked integer ("R6: x").
    assert!(
        stdout.contains("R6: 8") && !stdout.contains("R6: x"),
        "'length of a constant's string field must be 8 (reference: Questa \
         2021.4 prints 8) — hdlsim prints an x-marked integer\n{combined}"
    );

    // RED: the concatenation of the sliced field with integer'image must
    // print cleanly ("Omega-2"), not raw store bytes.
    assert!(
        stdout.contains("R7: Omega-2"),
        "a sliced constant field inside a concatenation must print the \
         folded value\n{combined}"
    );

    assert!(
        stdout.contains("CONST_FIELD_SLICE_DONE"),
        "the fixture must run to completion\n{combined}"
    );
    assert_eq!(
        code,
        Some(0),
        "a correct simulator passes every row of this fixture\n{combined}"
    );
}
