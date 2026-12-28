//! Concurrent-assert action blocks (IEEE 1800-2017 16.10
//! `action_block ::= statement_or_null [else statement_or_null]`): a PASS
//! action may appear without `else` before it, with or without a following
//! else action. Vendor XPM memory models use
//! `assert property (...) $info(...); else $info(...);`.
//!
//! Bug being pinned (found compiling the vendor XPM xpm_memory.sv): hdlsim
//! only accepted `) else stmt;` or `) ;` after the property and reported
//! `error[E0301]: expected `;` to end the property declaration` at the pass
//! action, then `unexpected `else` in module body`.
//!
//! hdlsim parses the actions but executes only the else action (pass
//! actions are parsed, not simulated) — Questa also executes the pass
//! action on each successful evaluation, so its transcript additionally
//! contains `R9 pass_action`/`R8 pass_action` lines that hdlsim must not
//! produce and the test must not require.
//!
//! Questa 2021.4 ground truth (`vlog -sv` + `vsim -c "run 100ns; quit -f"`,
//! fresh dir): `R8 pass_action`, `R9 pass_action`, `R1 a=0 c=1`, `DONE`,
//! exit 0, 0 compile errors, no assertion failures. hdlsim must match the
//! R1 row and DONE and stay silent on the pass actions.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn concurrent_assert_pass_and_else_action_blocks_compile() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_sva_action/tb_sva_action.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_sva_action"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "pass-only and pass+else action blocks must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 a=0 c=1") && stdout.contains("DONE"),
        "the scenario must run to completion\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("pass_action"),
        "pass actions are parsed but not simulated; hdlsim must stay silent\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("assertion failed"),
        "every property holds; no assertion may fail\n{stdout}{stderr}"
    );
}
