//! Report statements inside case branches inside a procedure must
//! execute like any other statement.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: C1=A, C2=B, C3=C,
//! C4=D): the kernel maps the procedure's in-case reports to an
//! unsupported system task (`$check`) and drops them — no C lines print
//! at all. (The case-range matching defect is covered separately by
//! vhdl_case_range; this fixture fails on both today.)

use std::path::PathBuf;
use std::process::Command;

#[test]
fn reports_inside_case_branches_in_procedures_execute() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_case_proc_report/tb_caserange.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_caserange"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for expect in ["C1=A", "C2=B", "C3=C", "C4=D"] {
        assert!(
            stdout.contains(expect),
            "each call's case branch must report ({})\n{}{}",
            expect,
            stdout,
            stderr
        );
    }
}
