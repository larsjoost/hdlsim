//! Array-of-real element reads decode IEEE-754: indexing an
//! array-of-real constant or signal yields the element's f64 value, not
//! its bit pattern read as an integer (which poisoned downstream real
//! math through log/sqrt/exponential chains).

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn real_array_constant_and_signal_elements_decode() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_real_array_elem_tb.vhd");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_real_array_elem",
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
        stdout.contains("PROBE PASS"),
        "expected PROBE PASS in output\n{}{}",
        stdout,
        stderr
    );
}
