//! A concurrent function-call signal assignment evaluates once at
//! initialization and once per event on the signals it reads.
//!
//! Rule (IEEE 1076-1993/2008 concurrent statement semantics): a concurrent
//! signal assignment is equivalent to a process containing the assignment
//! and a final WAIT ON the signals it reads. The function executes once in
//! the process's initial run and once per event on those signals; activity
//! on unrelated signals of the same architecture must not re-run it.
//! Function side effects (REPORT) make the evaluation count observable,
//! and the count is deterministic.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture:
//! exactly one "CALL A" evaluation, exactly two "CALL B" evaluations,
//! Q1=7, Q2=9, CONCURRENT_CALL_EVAL_DONE):
//! - The A call (args never change after initialization) must evaluate
//!   exactly once. hdlsim currently re-runs it on every delta of the
//!   unrelated storm (8 times, identical arguments).
//! - The B call (one genuine event on its argument) must evaluate exactly
//!   twice — initial plus event. hdlsim currently runs it 8 times,
//!   including stale-argument re-runs.
//! - Controls Q1/Q2 (the summed values are correct on both sims) pin that
//!   only the evaluation count is wrong, not the result.
//!
//! Census context: a floating-point atan2 unit's debug checker drives
//! `q_test_i <= arctan(b_test_i, a_test_i)` concurrently; during the t=0
//! initialization storm hdlsim re-evaluates it on every delta (hundreds of
//! calls with unchanged arguments), so the design's own zero-guard assert
//! fires ~470 times where the reference simulator fires it once.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_concurrent_call_eval/concurrent_call_eval.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "concurrent_call_eval"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn count_matches(stdout: &str, needle: &str) -> usize {
    stdout.lines().filter(|l| l.contains(needle)).count()
}

#[test]
fn concurrent_call_evaluates_once_per_event() {
    let (stdout, stderr) = run_tb();
    let a_calls = count_matches(&stdout, "CALL A x=");
    let b_calls = count_matches(&stdout, "CALL B x=");
    assert_eq!(
        a_calls, 1,
        "a concurrent function-call assignment whose arguments never \
         change after initialization must evaluate exactly once (LRM: \
         equivalent to a process with WAIT ON the signals it reads) — \
         found {a_calls} evaluations\n{stdout}{stderr}"
    );
    assert_eq!(
        b_calls, 2,
        "a concurrent function-call assignment must evaluate once at \
         initialization plus once per event on its argument — found \
         {b_calls} evaluations\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("CALL B x=5 y=4"),
        "the event-driven re-evaluation must see the updated argument\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("Q1=7") && stdout.contains("Q2=9"),
        "the concurrent call results must stay correct\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("CONCURRENT_CALL_EVAL_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
