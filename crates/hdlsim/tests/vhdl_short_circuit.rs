//! LRM 1076 §8.1 short-circuit control forms: predefined `and`/`or` on
//! BOOLEAN/BIT operands must not evaluate the right operand when the left
//! decides the result. The probe runs two concurrent-assign conditions
//! with a side-effecting impure function in the right operand: one whose
//! left operand stays definitively false (the function must never run)
//! and one whose left operand turns true mid-run (the function must run
//! and the selected value must be the function's return) — reference
//! behavior confirmed on Questa 2021.4.

use std::path::Path;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn guarded_right_operand_evaluates_once() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_short_circuit/cond_probe.vhd");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "cond_probe",
            fixture.to_str().unwrap(),
            "--max-time",
            "20ns",
        ])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let all = format!("{stdout}{stderr}");
    assert!(out.status.success(), "{}", all);
    // The left operand stays definitively false for the whole run: the
    // guarded right operand must never be evaluated.
    assert!(!all.contains("peek_skip body"), "{}", all);
    // The left operand becomes true at t=1 ns: the guarded right operand
    // must be evaluated from then on, and the selected value must be the
    // function's return.
    assert!(all.contains("peek_eval body"), "{}", all);
    assert!(all.contains("o_eval=00000010"), "{}", all);
    assert!(all.contains("PASS"), "{}", all);
}
