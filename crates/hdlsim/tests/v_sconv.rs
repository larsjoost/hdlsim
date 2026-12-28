//! Elaboration-folded conv_integer(signed) must be two's-complement (bug 28).
//!
//! Rule (std_logic_arith): CONV_INTEGER(SIGNED(v)) returns the signed
//! two's-complement value of v, at elaboration time as at runtime. A
//! lookup-table initializer that indexes with signed arguments therefore
//! reads negative addresses for the upper half of the address space.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! with entry(i) = integer(c * log10(1.0 + 10.0**(signed_arg(i)/c))) folded
//! into a signal initializer, entries 257/412/413 (signed args -255/-100/-99)
//! must be 0. hdlsim folds CONV_INTEGER(SIGNED(...)) as UNSIGNED in the
//! elaboration constant-folding path and produces 1/156/157 — the runtime
//! path is correct, only the fold drops the sign. This poisons every LUT
//! built from ascending-range addresses at elaboration time.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_sconv/tb_elabmem.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_elabmem"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn folded_signed_conv_integer_preserves_twos_complement() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("M257=00000000"),
        "LUT entry 257 (signed arg -255) must fold to 0\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("M413=00000000"),
        "LUT entry 413 (signed arg -99) must fold to 0\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("M412=00000000"),
        "LUT entry 412 (signed arg -100) must fold to 0\n{}{}",
        stdout,
        stderr
    );
}
