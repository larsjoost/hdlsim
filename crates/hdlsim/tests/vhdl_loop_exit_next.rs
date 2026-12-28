//! Regression test: VHDL `next` skips to the loop step (LRM 1076 §10.12) and
//! `exit` leaves the loop but not the process (§10.11). A regression lowered
//! both to `break`, so the first `next` ended the whole loop.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

/// `next` (plain and `next when c;`) must skip only the current iteration;
/// `exit` must end its loop early while the process keeps running.
#[test]
fn next_skips_iteration_and_exit_ends_only_the_loop() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "loop_jumps_tb"])
        .arg(fixture("loop_jumps_tb.vhd"))
        .output()
        .expect("runs");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "run failed:\n{all}");
    // odd: 5 iterations (1,3,5,7,9); even: 5 (0,2,4,6,8);
    // stop: 4 (i=0..3, exit at i=4); tail: statements after the exit ran.
    assert!(all.contains("JUMPS odd=5 even=5 stop=4 tail=1"), "{all}");
    assert!(!all.contains("warning"), "{all}");
}

/// A labeled `exit L1` from inside a NESTED loop must unwind both loops
/// (LRM 1076 §10.11: the label names the outer loop). A regression lowered
/// it to a plain break, which left only the inner loop — the outer loop
/// kept iterating forever. `exit L1` after a finished inner loop must
/// still work, and unlabeled exits stay innermost.
#[test]
fn labeled_exit_from_nested_loop_leaves_both_loops() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "loop_exit_label_tb"])
        .arg(fixture("loop_exit_label_tb.vhd"))
        .output()
        .expect("runs");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "run failed:\n{all}");
    // both: exit L1 from the inner loop of iteration 2 unwinds the outer
    // loop too -> i stops at 2; after: the labeled exit with a finished
    // inner loop fires from the outer level -> i stops at 1;
    // plain: the unlabeled inner exit ends only the inner loop, so the
    // outer loop runs to completion -> 10 increments.
    assert!(all.contains("EXITLBL both=2 after=1 plain=10"), "{all}");
    assert!(!all.contains("warning"), "{all}");
}
