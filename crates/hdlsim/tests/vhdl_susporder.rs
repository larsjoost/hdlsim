//! The suspend-walk memo (`suspends_cache`) must not outlive a body
//! registration, and a suspending callee must refuse the runtime-slot
//! deferral outright.
//!
//! Regression shape: site 1 caches a non-suspending function's walk
//! result and defers its constant to a t=0 runtime slot; a later
//! declaration registers a suspending function body. A site after that
//! registration must still see the suspending body (X binding + the
//! not-constant warning) instead of inheriting a stale memo entry —
//! and the pre-registration site must keep its deferred value intact.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn body_registration_invalidates_the_suspend_memo() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_susporder_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_susporder"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "expected exit 0\n{}{}",
        stdout,
        stderr
    );
    // Site 1: the pure callee defers and the slot settles at t=0.
    assert!(
        stdout.contains("early=6"),
        "the pre-registration constant must defer to its runtime slot\n{}{}",
        stdout,
        stderr
    );
    // Site 2: the suspending callee refuses deferral — X binding with
    // the not-constant warning (elaboration diagnostics go to stderr),
    // never a silently deferred value.
    assert!(
        stderr.contains("constant initializer is not constant; treated as X"),
        "the suspending callee must keep the X binding and warn\n{}{}",
        stdout,
        stderr
    );
}
