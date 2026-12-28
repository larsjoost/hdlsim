//! A real-valued time literal in `wait for` advances time: `WAIT FOR
//! 1.25 ns` suspends 1_250_000 fs (hdlsim's time base is fs). A
//! fractional delay folding to 0 makes the clock generator loop with
//! zero delay and trips the delta-cycle limit.
//!
//! Questa 2021.4 ground truth (vsim -t fs): posedges at now = 1250000,
//! 3750000, 6250000, 8750000, 11250000 fs. (With Questa's default ns
//! resolution the waits round to 1 ns — a resolution artifact.)

use std::path::PathBuf;
use std::process::Command;

#[test]
fn real_wait_literal_suspends_its_exact_femtoseconds() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_wait_real_delay/tb_wait_real_delay.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "fx_rdel",
            "--max-time",
            "30ns",
            "--max-wall",
            "10s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for (line, why) in [
        ("RDEL cnt=1 now=1.25ns", "first posedge at 1.25 ns"),
        ("RDEL cnt=2 now=3.75ns", "second posedge at 3.75 ns"),
        ("RDEL cnt=3 now=6.25ns", "third posedge at 6.25 ns"),
        (
            "RDEL cnt=5 now=11.25ns",
            "the 2.5 ns period keeps exact fs grid",
        ),
    ] {
        assert!(stdout.contains(line), "{why}\n{stdout}{stderr}");
    }
    assert!(
        out.status.success(),
        "the real-delay clock must advance time, not loop in deltas\n{stdout}{stderr}"
    );
}
