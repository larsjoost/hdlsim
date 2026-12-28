//! End-to-end test for Xilinx UNISIM `unisim_VPKG.vhd` support: the corpus
//! package (library `unisim`) compiles against minimal `IEEE_dummy.VITAL_*`
//! stubs and its functions simulate correctly — including constrained
//! `string` variables (`'length`/`'low`/`'high`, element reads/writes) and
//! 8-bit ASCII character literals in string-typed assignment targets.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn unisim_vpkg_compiles_and_simulates() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fx = manifest.join("tests/fixtures/vhdl_unisim_vpkg");
    let corpus_vhdl = manifest.join("tests/corpus/vhdl");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_vpkg",
            "--max-time",
            "1us",
            "--max-wall",
            "30s",
        ])
        .arg("-L")
        .arg(format!("unisim={}", corpus_vhdl.display()))
        .arg("-L")
        .arg(format!("ieee_dummy={}", fx.join("ieee_dummy").display()))
        .arg(fx.join("tb_vpkg.vhd"))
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
    assert!(stdout.contains("PASS: unisim vpkg functions"), "{}", stdout);
    assert!(!stderr.contains("unknown type"), "{}", stderr);
}

/// The package file alone must compile without diagnostics (the corpus
/// group registers `ieee_dummy` for its `IEEE_dummy.VITAL_*` context clauses).
#[test]
fn unisim_vpkg_check_is_clean() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus_vhdl = manifest.join("tests/corpus/vhdl");
    let out = hdlsim()
        .args(["check"])
        .arg("-L")
        .arg(format!("unisim={}", corpus_vhdl.display()))
        .arg("-L")
        .arg(format!(
            "ieee_dummy={}",
            manifest
                .join("tests/fixtures/vhdl_unisim_vpkg/ieee_dummy")
                .display()
        ))
        .arg(corpus_vhdl.join("unisim_VPKG.vhd"))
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
        stdout.contains("check: ok") && !stdout.contains("error"),
        "{}{}",
        stdout,
        stderr
    );
}
