//! The 'delayed attribute must deliver the signal's historical value —
//! the value the signal carried the given delay ago (VHDL LRM 14.1 /
//! 4.3.2).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: D='1'): the kernel
//! returns 'x' from 'delayed.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn delayed_attribute_delivers_the_historical_value() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_attr_delayed/tb_delayed.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_delayed"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("D='1'"),
        "at t=4ns, clk'delayed(2ns) is the t=2ns value '1'\n{}{}",
        stdout,
        stderr
    );
}
