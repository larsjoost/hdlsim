//! Locals must shadow use-visible package homographs (bug 31).
//!
//! Rule (LRM 10.4/11.2, direct visibility): a name declared in the current
//! declarative region hides any homograph imported by a use clause. A
//! process-local `variable epsilon : real` shadows a package constant
//! EPSILON exported by a use-clause package, even when the constant's type
//! differs (real vs real-vector), and a local real variable shadows a real
//! constant of the same name.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! EPS=0.25, TAU=2, ACC=2.25. hdlsim resolves the locals' uses to the
//! package constants: epsilon reads 'x' and poisons its expressions,
//! tau_half silently substitutes the constant's value (2.0 -> 1.5708).

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_shadow");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_shadow"])
        .arg(dir.join("tb_shadow.vhd"))
        .current_dir(&dir)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn local_declarations_shadow_use_visible_homographs() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("EPS=2.500000e-01"),
        "local real variable named like an array constant must keep its own value\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("TAU=2.000000e+00"),
        "local real variable named like a real constant must keep its own value\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("ACC=2.250000e+00"),
        "expression over shadowed locals must use the locals' values\n{}{}",
        stdout,
        stderr
    );
}
