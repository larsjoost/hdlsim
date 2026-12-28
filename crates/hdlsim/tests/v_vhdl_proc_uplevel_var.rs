//! A procedure must write the enclosing process's variables directly
//! (LRM 1076-1993 8.4 / 1076-2008 10.4): an assignment to an uplevel
//! variable inside a procedure updates that variable for every type —
//! including 1-bit types like boolean.
//!
//! Original EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture):
//! - R1 `poke` (no-arg procedure): reference reads ok_v=false, cnt_v=5
//!   after the call. hdlsim reads ok_v=true — the procedure's write to
//!   the uplevel BOOLEAN variable is silently dropped, while the same
//!   procedure's write to the uplevel INTEGER variable lands (cnt_v=5).
//!   Any vendor procedure that flags a verdict/seen/state boolean in its
//!   enclosing process silently loses the update.
//! - R2 (out/inout parameters): reference and hdlsim agree — the
//!   explicit-parameter path writes both types correctly (pinned green).

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_proc_uplevel_var/tb_proc_uplevel_var.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_proc_uplevel_var"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn vhdl_proc_uplevel_boolean_write_lands() {
    let (stdout, stderr, code) = run();
    for row in [
        "R1: after uplevel write ok_v=false cnt_v=5",
        "R2: after inout-param ok_v=false cnt_v=10",
        "UPLEVEL_VAR_PASS",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert_eq!(code, Some(0), "run must exit 0\n{stdout}{stderr}");
}
