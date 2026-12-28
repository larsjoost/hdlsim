//! A port associated with `open` (or left unassociated) keeps its
//! declared default value (VHDL LRM 3.2.1.2 / 4.3.1.2).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: Y=9, Z=6): the
//! kernel leaves an open-associated port undriven — 'x' — instead of
//! applying the default (3), so Y reads x instead of 9.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn open_association_uses_the_declared_default() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_open_default/tb_openport.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_openport"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("Y=9"),
        "both ports open: the defaults 3*3 must drive Y\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("Z=6"),
        "b unassociated: the default 3 with a=2 must drive Z\n{}{}",
        stdout,
        stderr
    );
}
