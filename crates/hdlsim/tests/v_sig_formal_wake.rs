//! A signal-class procedure formal's writes are driver updates on the
//! associated actual (LRM 4.2.1/15.9): a reader sensitive to the actual
//! observes each write in the delta cycle, even when the write lands
//! mid-drain at t=0 while the reader is still queued for its initial
//! run — a wake swallowed there loses a beat forever.
//!
//! wake_probe.vhd: the reader (declared after the stimulus) must see
//! exactly two data beats — the t=0 all-ones write and the 10 ns
//! all-zeros write — then finish(0).
//!
//! Regressed (the t=0 write's wake fired while the reader was still
//! queued; the wake was swallowed and the reader never saw the beat):
//!   "the t=0 write never woke the reader" severity failure at the
//!   10 ns beat (the reader's first data observation is all-zeros).

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sig_formal_wake/wake_probe.vhd");
    // Run from the workspace root: keeps the parse cache in one place
    // for all fixture tests.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "wake_probe"])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn reader_sees_mid_drain_t0_write_from_signal_formal() {
    let (stdout, stderr) = run_probe();
    assert!(
        stdout.contains("PASSED"),
        "a reader sensitive to a signal-class formal's actual must see \
         the t=0 write and the 10 ns write\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("severity failure") && !stderr.contains("severity failure"),
        "the t=0 write must wake the reader, not be swallowed\n{stdout}{stderr}"
    );
}
