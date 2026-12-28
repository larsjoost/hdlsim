//! Builtin `ieee` VITAL type packages (`VITAL_Timing`, `VITAL_Primitives`):
//! vendor primitive packages (`unisim_VPKG.vhd` does `use IEEE.VITAL_Timing.all`)
//! need the table-symbol enumeration and the 2-D state-table type. The design
//! side declares constants of those types and indexes the table — a plain
//! `unknown type 'vitalstatetabletype'` before the builtin packages existed.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

#[test]
fn vital_types_support_state_table_constants() {
    let fx = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_vital_types");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_vital_types",
            "--max-time",
            "1us",
            "--max-wall",
            "30s",
        ])
        .arg(fx.join("tb_vital_types.vhd"))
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
    assert!(stdout.contains("PASS: vital table"), "{}", stdout);
    assert!(!stderr.contains("unknown type"), "{}", stderr);
}
