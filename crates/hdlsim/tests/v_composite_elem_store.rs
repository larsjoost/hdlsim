//! A store into an element or subarray of a composite signal must be
//! readable back.
//!
//! Rule (IEEE 1076-1993/2008 signal-assignment semantics): assigning a
//! record value to a single element of a two-level array signal (an
//! array-of-array-of-records type), to a whole subarray slice, or to a
//! whole record signal updates that signal's value; any later read of
//! the stored location — a field select, a record-equality comparison,
//! or a whole-element copy — returns the stored value.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 9 rows passing, 0 errors):
//! - R1 (the census shape): per-element stores `m(0)(i) <= a(i)` inside a
//!   FOR-GENERATE into a two-level array-of-records signal leave the
//!   elements uninitialized — the field readback does not return the
//!   stored value.
//! - R2 (plain concurrent element store), R3 (process element store),
//!   R5 (whole-subarray store): same — the store is not visible on
//!   readback.
//! - R4: a whole-record store to a bare record signal reads back raw
//!   memory bits instead of the stored value.
//! - R6 (record equality), R7 (whole-record variable copy), R8
//!   (whole-subarray variable copy): the stored value is not intact
//!   regardless of the read path.
//! - Control R9: per-element stores into a one-level array-of-records
//!   signal read back correctly — the defect hits stores into elements
//!   or subarrays of two-level composites and whole record signals.
//!
//! Census context: float_multistream_operator's assign_first_stage writes
//! `stage_array_i(0)(i) <= a(i)` into a two-level array-of-float_t
//! signal; under hdlsim those elements stay uninitialized, so the compare
//! tree at every downstream stage sees meta-valued float_t operands and
//! tb_float_multistream_max fails 247 "Float zero representation error"
//! checks, while the reference simulator runs the same testbench with
//! zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_composite_elem_store/composite_elem_store.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "composite_elem_store_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The two-level store rows: the expected transcript line and the rule it
/// pins (see the module docs for the full bug-spec context).
const READBACK_ROWS: [(&str, &str); 8] = [
    (
        "R1: true",
        "per-element stores inside a FOR-GENERATE into a two-level \
         array-of-records signal must be readable back",
    ),
    (
        "R2: true",
        "a plain concurrent element store into a two-level signal must \
         be readable back",
    ),
    (
        "R3: true",
        "a process element store into a two-level signal must be \
         readable back",
    ),
    (
        "R4: true",
        "a whole-record store to a record signal must read back the \
         stored value, not raw memory bits",
    ),
    (
        "R5: true",
        "a whole-subarray concurrent store into a two-level signal \
         must be readable back",
    ),
    (
        "R6: true",
        "a stored two-level element must compare equal to its source \
         record",
    ),
    (
        "R7: true",
        "a whole-record copy of the stored record signal must hold the \
         stored value",
    ),
    (
        "R8: true",
        "a whole-subarray copy of the stored row must hold the stored \
         elements",
    ),
];

#[test]
fn composite_elem_store_reads_back() {
    let (stdout, stderr) = run_tb();
    for (row, why) in READBACK_ROWS {
        assert!(
            stdout.contains(row),
            "a store into a composite signal element/subarray must be \
             readable back: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("COMPOSITE_ELEM_STORE_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn composite_elem_store_control_passes() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R9: true"),
        "per-element stores into a one-level array-of-records signal \
         (control) must read back correctly\n{}{}",
        stdout,
        stderr
    );
}
