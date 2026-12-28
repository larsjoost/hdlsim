//! A FOR-loop-indexed element write into a record's named-array-type
//! field, on a signal whose type mark is a resolved SUBTYPE, must land on
//! the iteration's own element. LRM 1076-1993 8.5 / 1076-2008 10.5: the
//! index expressions of a signal-assignment target are evaluated when the
//! assignment statement executes — inside a for-loop, each iteration
//! assigns its own current index.
//!
//! Original EXPECTED-RED bug spec (fixed on this branch; reference =
//! Questa 2021.4 on the same fixture, R1: '1''0''0''1', R2: '1''0''0''0',
//! R3: '1''1''1''1', PASS, 0 errors):
//! - R3: `chan_i.lane(k) <= '1'` in a `for k in 1 to 4` loop reads back
//!   '0''0''0''0' — every loop-indexed write is dropped. Mechanism
//!   evidence (probes): a one-iteration loop lands its write one element
//!   late (the loop counter's exit value), and spacing iterations with a
//!   wait makes all writes land — the driver update re-evaluates the
//!   lvalue's index expression at apply time, after the hidden
//!   loop-counter signal has advanced, instead of freezing it at
//!   assignment time.
//! - Controls R1 (static index) and R2 (constant index inside the loop)
//!   passed before the fix.
//!
//! Vendor shape: clocked bookkeeping processes write per-lane flag arrays
//! inside record signals with a loop-indexed field select; every flag is
//! lost. (Questa 2021.4 SIGSEGVs loading the same shape on an UNRESOLVED
//! record — vendor bug — so the reference uses the resolved-subtype
//! shape, which is also the project-relevant one.)

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_rec_field_rt_idx/tb_rec_field_rt_idx.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_rec_field_rt_idx"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn vhdl_rec_field_loop_index_write_lands_per_iteration() {
    let (stdout, stderr, code) = run();
    for row in [
        "R1: LANE='1''0''0''1'",
        "R2: LANE='1''0''0''0'",
        "R3: LANE='1''1''1''1'",
        "RT_IDX_FIELD_PASS",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert_eq!(code, Some(0), "run must exit 0\n{stdout}{stderr}");
}
