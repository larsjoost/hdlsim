//! Signal-assignment waveform semantics: inertial assignments reject a
//! pending pulse that falls inside the new transaction's rejection
//! window; transport keeps all transactions but still deletes those at
//! or after the last new transaction's time (VHDL LRM 8.4).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: P9='0', Q17='1'):
//! the kernel keeps the 5 ns pulse on the inertial signal (P9='1') and
//! keeps the deleted 15 ns transaction on the transport signal
//! (Q17='0').

use std::path::PathBuf;
use std::process::Command;

fn run_waveforms() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_waveforms/tb_waveforms.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_waveforms"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn inertial_assignment_rejects_the_swallowed_pulse() {
    let (stdout, stderr) = run_waveforms();
    assert!(
        stdout.contains("P9='0'"),
        "the 1@5ns pulse must be rejected by the later 0@15ns assignment\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("P14='1'") && stdout.contains("P17='1'"),
        "the 1@12ns transaction must survive and hold\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn transport_assignment_deletes_the_superseded_tail() {
    let (stdout, stderr) = run_waveforms();
    assert!(
        stdout.contains("Q9='1'") && stdout.contains("Q14='1'"),
        "the transport signal must keep its earlier transactions\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("Q17='1'"),
        "the 0@15ns transaction must be deleted by the new 1@12ns\n{}{}",
        stdout,
        stderr
    );
}
