//! A field assignment into an element of an array-of-records VARIABLE at
//! a RUNTIME index must take effect. LRM 1076-1993 8.5 / 1076-2008 10.5:
//! the target of a variable assignment may be an indexed element whose
//! index is any expression of the index subtype, and a selected field of
//! such an element; the update is immediate and the next read of the
//! location returns the stored value.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all rows storing, `PASS`, 0 errors):
//! - R1: `tbl_v(idx_v).loc := 17` with `idx_v` a variable index reads
//!   back 0 — the field write is dropped and the location keeps its
//!   default.
//! - R4/R5 are downstream of R1: the whole variable copy to a signal
//!   publishes the unmodified table, and the whole + subelement merge
//!   reads the default.
//! - Control R2 (static index) and R3 (whole-element write) pass.
//!
//! Vendor-testbench shape: a clocked bookkeeping process maintains a
//! table variable with `tbl_v(idx).loc := ptr` updates and whole-copies
//! it to a signal for the checker; the checker then sees every entry
//! unallocated and reports a location mismatch on every frame.

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_arr_var_field_rt_idx/arr_var_field_rt_idx_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "arr_var_field_rt_idx_tb"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn vhdl_arr_var_runtime_index_field_write_stores() {
    let (stdout, stderr, code) = run();
    for row in [
        "R1 runtime-index field write = 17",
        "R2 static-index field write = 18",
        "R3 runtime-index whole-element write = 19",
        "R4 whole variable copy to signal = 17",
        "R5 whole + subelement merge = 0/1",
        "PASS: vhdl array-of-records variable field stores",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert!(
        !stdout.contains("lost") && !stdout.contains("broken"),
        "no store may be dropped\n{stdout}{stderr}"
    );
    assert_eq!(code, Some(0), "run must exit 0\n{stdout}{stderr}");
}
