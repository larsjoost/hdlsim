//! An element of a real-marked const blob must stay real-marked through
//! `$const_idx`, so a later field `Sel` fires the 64-bit-slice rule.
//! eval_const_idx dropped the marker for any element wider than 64 bits
//! (an array-of-record element is 2×f64), so `C(0).a` read the correct
//! bits as an unmarked blob: `real'image` printed the raw f64 bit
//! pattern (4599688140789696751) and every real arithmetic on it ran as
//! an integer op over the bit pattern — the math design's
//! stochastic-round and error-checker families.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

#[test]
fn const_record_array_field_stays_real() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb"])
        .arg(fixture("vhdl_const_rec_arr_real_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "const record-array real fields must keep the real marker, run said:\n{stdout}"
    );
    assert!(stdout.contains("x=4.040000e-01"), "{stdout}");
    assert!(stdout.contains("sub=6.000000e-03"), "{stdout}");
    assert!(stdout.contains("mul=4.040000e+01"), "{stdout}");
    assert!(stdout.contains("match"), "{stdout}");
    // The unmarked defect spells raw bits.
    assert!(!stdout.contains("4600949436915736"), "{stdout}");
}
