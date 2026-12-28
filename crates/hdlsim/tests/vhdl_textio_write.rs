//! std.textio WRITE honors its parameters (LRM 16.4.1): `field` pads the
//! value to the given width (right-justified by default, left with
//! `justified => left`), and a TIME value written with `unit => ns`
//! prints the value scaled to that unit ("5 ns").
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: "    42|", "7  ",
//! "5 ns"): the kernel prints "*|" (the field parameter corrupts the
//! integer), "7" (field/justification ignored), "LK@" (the time write is
//! garbage).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn write_field_justification_and_time_unit_format_the_line() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_textio_write/tb_wr.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_wr"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("    42|"),
        "42 with field 6 must be right-justified to width 6\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("7  "),
        "7 with field 3 justified left must be padded right\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("5 ns"),
        "a time written with unit => ns must print \"5 ns\"\n{}{}",
        stdout,
        stderr
    );
}
