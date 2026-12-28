//! force overrides any driver on a net or variable and holds the forced
//! value; release removes the force and the value stays unchanged until
//! the next procedural assignment (Verilog LRM 11.5/10.4).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: f=0, r=0): the
//! kernel ignores `force a = 1'b0` — the value stays the process-driven
//! 1 (f=1, r=1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn force_overrides_and_release_holds_until_the_next_assignment() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_force/tb_force.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_force"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("f=0"),
        "while forced to 0, the reg must read 0\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("r=0"),
        "after release with no further assignment, the value must stay 0\n{}{}",
        stdout,
        stderr
    );
}
