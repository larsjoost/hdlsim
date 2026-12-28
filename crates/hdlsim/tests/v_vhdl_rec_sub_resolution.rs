//! Subelement writes into a signal whose type mark is a RESOLVED subtype
//! of a record must go through the record resolution function, per
//! subelement. LRM 1076-1993 4.3.2 / 1076-2008 5.6.2: a resolved signal's
//! value is the resolution of its drivers through the resolution function;
//! a write to a field the function does not copy resolves away.
//!
//! Original EXPECTED-RED bug spec (fixed on this branch; reference =
//! Questa 2021.4 on the same fixture, R1: '0''0''0''0', R2: '1''0''1''0',
//! PASS, 0 errors):
//! - R1: element writes into the field the resolution function ignores
//!   (`data`) read back '1''0''1''0' — the writes land in the raw mirror
//!   and the record resolution function is never applied to subelement
//!   stores.
//! - Control R2 (element writes into the merged field `mark`, whose
//!   resolution result equals the driven values here) passed before the fix.
//!
//! Same family, noted in the PR: undriven subelements of an
//! UNINITIALIZED resolved record read 'X' under hdlsim vs 'U' under
//! Questa. The multi-driver merge of record subelements is future work —
//! this spec pins the single-driver bypass first.
//!
//! Vendor shape (PR #424's follow-up): a resolved-subtype record signal
//! whose per-module flag field is written element-wise in the testbench —
//! hdlsim's reads see raw driven bits instead of the resolution result.

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_rec_sub_resolution/tb_rec_sub_resolution.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_rec_sub_resolution"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn vhdl_rec_sub_resolution_resolves_subelement_writes() {
    let (stdout, stderr, code) = run();
    for row in [
        "R1: DATA='0''0''0''0'",
        "R2: MARK='1''0''1''0'",
        "SUB_RESOLUTION_PASS",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert_eq!(code, Some(0), "run must exit 0\n{stdout}{stderr}");
}
