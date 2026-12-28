//! Declarations inside a generate branch behave like ordinary module items:
//! an attribute specification attaches to the declaration it precedes (it is
//! not an item), and an inline `enum` type's labels are constants of the
//! enclosing scope (IEEE 1800-2017 A.1.5/5.12; 6.19).
//!
//! Questa 2021.4 ground truth: `EGS state=0`, `EGS tick=0`, exit 0,
//! "Errors: 0, Warnings: 0".

use std::path::PathBuf;
use std::process::Command;

#[test]
fn enum_labels_and_attributes_in_generate_branch_resolve() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_enum_gen_scope/tb_enum_gen_scope.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "tb",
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
        "the generate-branch enum FSM must compile and run; the attribute string must attach to\n\
         its declaration (not surface as an item) and the enum labels must resolve in scope\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("EGS state=0"),
        "the enum-typed variable must hold its label default EGS_IDLE (3'b000)\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("EGS tick=0"),
        "the always block must lower and run without touching tick (clock idle)\n{stdout}{stderr}"
    );
}
