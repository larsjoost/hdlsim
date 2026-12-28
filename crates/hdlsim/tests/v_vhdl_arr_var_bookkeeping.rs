//! A clocked bookkeeping process that maintains an array-of-records
//! table VARIABLE with runtime-index field writes, then whole-copies it
//! to a SIGNAL for another process, must publish every entry. LRM
//! 1076-1993 8.5 / 1076-2008 10.5 (variable assignment, immediate
//! update of indexed-element field targets) + 8.4 / 10.4 (signal
//! assignment observes the variable's value).
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture, 8 frames allocated, all verified, `PASS`, 0 errors):
//! the runtime-index field writes are dropped, so the table signal
//! reads all-default and every frame reports "entry not retained" and
//! "loc mismatch, read=0" — the checker's expectations fall back to the
//! running pointer, the vendor-testbench failure shape.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn vhdl_arr_var_bookkeeping_table_publishes_entries() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_arr_var_bookkeeping/arr_var_bookkeeping_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "arr_var_bookkeeping_tb"])
        .arg(&f)
        .args(["--max-time", "300ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("PASS: vhdl array-of-records table bookkeeping"),
        "expected the PASS marker in the transcript\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("entry not retained"),
        "every entry must be retained\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("loc mismatch") && !stdout.contains("span mismatch"),
        "no field may diverge from the written values\n{stdout}{stderr}"
    );
    assert!(out.status.success(), "run must exit 0\n{stdout}{stderr}");
}
