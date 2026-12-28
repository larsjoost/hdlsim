//! CLEAN-PIN companion to `v_vhdl_arr_var_field_rt_idx` and
//! `v_vhdl_arr_var_bookkeeping`: neighboring composite-store shapes that
//! already behave per LRM (Questa 2021.4-pinned, all rows storing) and
//! MUST STAY GREEN when the runtime-index field-write defect is fixed.
//! If any row here goes red, the fix overreached.
//!
//! LRM 1076-1993 8.5 / 1076-2008 10.5: field writes into plain record
//! variables (C1), static-index field writes into array-of-records
//! variables (C2), whole-element writes at a runtime index (C3),
//! runtime-index element reads (C4), whole copies of array-of-records
//! variables to signals (C5), literal record aggregates to signals
//! (C6), subelement assigns merging with a preceding whole assign (C8),
//! scalar-element array variable copies (C7), and reads of
//! pre-initialized array-of-records signals (C9).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn vhdl_composite_variable_store_neighbors_stay_green() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_arr_var_store_clean/arr_var_store_clean_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "arr_var_store_clean_tb"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for row in [
        "C1 record variable field write = 41",
        "C2 static-index field write = 42",
        "C3 runtime-index whole-element write = 43",
        "C4 runtime-index element read = 43",
        "C5 whole variable copy to signal = 42",
        "C6/C8 literal store + merge = 44/9",
        "C7 array-of-scalar variable copy = 4,5,6",
        "C9 pre-initialized table read = 11,22",
        "PASS: vhdl composite variable store neighbors",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert!(out.status.success(), "run must exit 0\n{stdout}{stderr}");
}
