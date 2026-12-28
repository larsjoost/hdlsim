//! An array-of-records IN port must deliver every element's value.
//!
//! Rule (IEEE 1076-1993/2008 port semantics): a signal of an
//! array-of-records type associated with an IN port makes the port's value
//! equal to the actual's value — each element an ordinary composite copy.
//! Reading the formal inside the consumer must return exactly what the
//! actual holds, for every element and every field, so a REAL equality
//! against a copied element's value field holds when the values are equal.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 9 rows passing, 0 errors):
//! - R1-R5 (the census shape): an array-of-records IN port feeding a
//!   combinational whole-array copy must deliver every element's REAL
//!   value field so that `cp(i).v = 2.0 + i` holds. hdlsim currently loses
//!   the REAL type marker on the copy: real'image prints the expected
//!   values yet the equality is false.
//! - R9: a non-real (bit-vector) field through the same port must arrive
//!   bit-correct (it currently does — kept adjacent to the red rows so the
//!   fixer sees the copy breaks only the REAL field's participation).
//! - Controls R6 (a scalar record through an IN port), R7 (an
//!   array-of-integer IN port), R8 (the actual signal itself) already
//!   pass.
//!
//! Census context: a floating-point multistream max/min unit feeds a
//! compare tree whose elements arrive through an array-of-records port;
//! under hdlsim the compare rejects every operand with "Float zero
//! representation error" and the testbench fails 247 checks, while the
//! reference simulator passes the same testbench with zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_arr_port_copy/arr_port_copy.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "arr_port_copy_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn arr_port_copy_delivers_every_element() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1=true",
            "element 0 of an array-of-records IN port must compare equal \
             to the actual's value",
        ),
        (
            "R2=true",
            "element 1 of an array-of-records IN port must compare equal \
             to the actual's value",
        ),
        (
            "R3=true",
            "element 2 of an array-of-records IN port must compare equal \
             to the actual's value",
        ),
        (
            "R4=true",
            "element 3 of an array-of-records IN port must compare equal \
             to the actual's value",
        ),
        (
            "R5=true",
            "element 4 of an array-of-records IN port must compare equal \
             to the actual's value",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "an array-of-records IN port must deliver every element's \
             value: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("ARR_PORT_COPY_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn arr_port_copy_controls_pass() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R6=true",
            "a scalar record through an IN port (control) must deliver \
             correctly",
        ),
        (
            "R7=true",
            "an array-of-integer IN port (control) must deliver correctly",
        ),
        (
            "R8=true",
            "the actual signal itself (control) must be populated",
        ),
        (
            "R9=true",
            "a non-real field through the same array-of-records port \
             (control) must arrive bit-correct",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "array-port-copy control row must hold: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}
