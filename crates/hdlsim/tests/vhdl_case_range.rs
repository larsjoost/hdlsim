//! Case statement range choices (`when low to high`) must match any
//! value inside the range (VHDL LRM 8.7); only a miss falls to
//! `when others`.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: W2=B): the kernel
//! never matches a range choice — x=2 falls through to `others` and the
//! kernel prints W3=C.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn case_range_choice_matches_values_inside_the_range() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_case_range/tb_casereport.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_casereport"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("W2=B"),
        "x=2 must match `when 1 to 3`\n{}{}",
        stdout,
        stderr
    );
    assert!(
        !stdout.contains("W3=C"),
        "x=2 must not fall through to `others`\n{}{}",
        stdout,
        stderr
    );
}
