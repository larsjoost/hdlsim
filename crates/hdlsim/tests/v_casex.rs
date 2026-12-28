//! Inside casex, x and ? literals in the case ITEMS are don't-cares
//! (Verilog LRM 9.5.1): item 4'b1??0 matches any vector of the form 1**0.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: r1=1, r2=0): the
//! kernel treats the ? item bits as z values that match nothing, so
//! v=4'b1010 does not match 4'b1??0 and falls to default (r1=0).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn casex_item_x_bits_are_dont_cares() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_casex/tb_casex_init.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_casex_init"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("r1=1"),
        "casex: 4'b1010 must match item 4'b1??0\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("r2=0"),
        "casex: 4'b1101 must not match 4'b1??0 (last bit differs)\n{}{}",
        stdout,
        stderr
    );
}
