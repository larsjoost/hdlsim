//! IF-generate labels must appear in hierarchical instance paths.
//!
//! The LRM's hierarchical-name rule includes the generate label for
//! conditional (IF/CASE) generates, matching Questa. Without the label,
//! a same-labelled instance inside a taken IF-generate collapses onto the
//! architecture-level instance's path: their internal signals and bridge
//! assigns merge (observable via `--list-signals`, and corrupting in
//! larger designs where the merged assigns double-drive).
//!
//! Proven red on base: without the label push the generate branch's
//! `gblk.u_mid.*` signals are absent from `--list-signals` (6 vs 9).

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

#[test]
fn if_generate_label_scopes_its_instances() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb", "--list-signals"])
        .arg(fixture("vhdl_gen_if_label_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    // The architecture-level instance keeps its own path...
    assert!(stdout.contains("u_mid.u_inner.x"), "{stdout}");
    // ...and the IF-generate branch's same-labelled instance is prefixed
    // with the generate label instead of collapsing onto it.
    assert!(stdout.contains("gblk.u_mid.u_inner.x"), "{stdout}");
    assert!(stdout.contains("gblk.u_mid.inner_x"), "{stdout}");
}
