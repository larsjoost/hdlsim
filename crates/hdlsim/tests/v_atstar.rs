//! An always @* block containing a blocking assignment is the standard
//! combinational-RTL shape (Verilog LRM 9.7.5): the implicit sensitivity
//! list contains the signals READ, the assignment runs once per read-set
//! change and settles. (Plain `case` and `if/else` behave the same.)
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: r1=1, r2=0): the
//! kernel re-arms the block on its own assignment and trips the
//! zero-delay process loop guard — the simulation stops and the displays
//! never print.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn always_at_star_with_assignment_settles_without_a_zero_delay_loop() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_atstar/tb_atstar.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_atstar"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !stdout.contains("zero-delay process loop"),
        "an always @* combinational block must not trip the zero-delay guard\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("r1=1") && stdout.contains("r2=0"),
        "the combinational block must track its input\n{}{}",
        stdout,
        stderr
    );
}
