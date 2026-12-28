//! Regression test for concurrent aggregate assignment targets:
//! `(hi, lo) <= vec;` distributes the value's bits left-to-right and the
//! statement stays sensitive to later source changes.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn aggregate_target_distributes_and_stays_sensitive() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_agg_target_conc_tb.vhd");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_agg_target",
            "--max-time",
            "100ns",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS: aggregate assignment target"),
        "{}",
        stdout
    );
    assert!(!stderr.contains("assertion failed"), "{}", stderr);
}
