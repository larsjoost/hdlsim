//! real'image must use the LRM 14.1 real image format: a mantissa with a
//! digit before the decimal point and an explicit E exponent, e.g.
//! 2.500000e+00 for 2.5 (Questa 2021.4: IMG=2.500000e+00, IMG0=5.000000e-01).
//!
//! EXPECTED-RED bug spec: the kernel prints its own stdout real format
//! ("2.5") instead of the LRM image format.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn real_image_uses_the_lrm_exponent_format() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_realimg/tb_realimg.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_realimg"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("IMG=2.500000e+00"),
        "real'image(2.5) must be the LRM image form\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("IMG0=5.000000e-01"),
        "real'image(0.5) must be the LRM image form\n{}{}",
        stdout,
        stderr
    );
}
