//! A variable declared with an inline `enum` type has the enum's declared
//! width — the base range's, 32 with no base type (IEEE 1800-2017 6.19).
//! A 3-state FSM (0 -> 7 -> 1 -> 0) distinguishes a 3-bit variable from a
//! 1-bit truncation.
//!
//! Questa 2021.4 ground truth: `EW s2=7`, `EW s4=1`, `EW s6=0`, exit 0,
//! "Errors: 0, Warnings: 0".

use std::path::PathBuf;
use std::process::Command;

#[test]
fn inline_enum_variable_has_the_enums_declared_width() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_enum_var_width/tb_enum_var_width.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "tb",
            "--max-time",
            "1us",
            "--max-wall",
            "10s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "the enum-typed FSM must compile and run\n{stdout}{stderr}"
    );
    for (line, why) in [
        ("EW s2=7", "first edge: EW_IDLE -> EW_SEVEN (3'b111)"),
        ("EW s4=1", "second edge: EW_SEVEN -> EW_ONE (3'b001)"),
        ("EW s6=0", "third edge: EW_ONE -> EW_IDLE (3'b000)"),
    ] {
        assert!(
            stdout.contains(line),
            "{why} — the variable must hold the enum's full 3-bit value\n{stdout}{stderr}"
        );
    }
}
