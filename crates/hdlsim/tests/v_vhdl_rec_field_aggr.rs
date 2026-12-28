//! A whole-field aggregate write into a record signal's vector field must
//! map every element of the aggregate onto its position in the field.
//! LRM 1076-1993 8.5 + 7.3.2 / 1076-2008 10.5: an aggregate in a signal
//! assignment assigns each element its positional value; every element
//! must read back its own value.
//!
//! Original EXPECTED-RED bug spec (fixed on this branch; reference =
//! Questa 2021.4 on the same fixture, R1: '0''1''0''1', R2: '0''1''0''1',
//! PASS, 0 errors):
//! - R1: `reg_i.data <= ('0', '1', '0', '1')` reads back '0''0''0''1' —
//!   element 1 of the aggregate never lands; the whole-field aggregate
//!   write mis-maps one element.
//! - Control R2 (static per-element writes into the same field) passed
//!   before the fix.
//!
//! Related but distinct: the open `v_composite_elem_store` spec covers
//! stores of record VALUES into elements/subarrays of two-level arrays;
//! this is the aggregate into a single record's vector field.

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_rec_field_aggr/tb_rec_field_aggr.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_rec_field_aggr"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn vhdl_rec_field_aggregate_write_maps_every_element() {
    let (stdout, stderr, code) = run();
    for row in [
        "R1: DATA='0''1''0''1'",
        "R2: DATA='0''1''0''1'",
        "FIELD_AGGR_PASS",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert_eq!(code, Some(0), "run must exit 0\n{stdout}{stderr}");
}
