//! std.textio `write(l, <real>)` must spell the number, not the f64's
//! hex bits. fmt_text_value had no real arm: a real-marked 64-bit value
//! fell into the `w > 32` arm and printed `0x4059000000000000` for
//! 100.0 — the math design's error checker reported every accuracy
//! failure as "error = 0x4058fff9c0a26f81%" instead of a percentage.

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
fn textio_write_real_spells_the_number() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb"])
        .arg(fixture("vhdl_textio_real_write_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "write(l, real) must print decimal, run said:\n{stdout}"
    );
    assert!(stdout.contains("pct=27.5"), "{stdout}");
    assert!(stdout.contains("neg=-2.5"), "{stdout}");
    assert!(stdout.contains("err=30"), "{stdout}");
    assert!(!stdout.contains("0x405"), "{stdout}");
}
