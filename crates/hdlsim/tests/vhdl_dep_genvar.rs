//! A generate-context element slice whose bounds go through an integer
//! variable (`arr(i)(lo_v to lo_v + 31)`) must lower as a slice over the
//! element. Picking the variable (a Name-kind bound) as the slice base
//! demotes the element select into a bound slot and the write never lands.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn generate_variable_bound_deposit_lands() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_dep_genvar_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_depgen"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS: generate variable-bound deposit"),
        "{}",
        stdout
    );
}

/// The same deposit in parallel mode: every mem write path must publish its
/// post-write image, or the reader partition's apply_mem_image clobbers the
/// fresh word with the stale vals mirror (the boundary exchange drains all
/// queued publishes and the last image wins).
#[test]
fn generate_variable_bound_deposit_lands_parallel() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_dep_genvar_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_depgen", "--jobs", "2"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS: generate variable-bound deposit"),
        "{}",
        stdout
    );
}
