//! A qualified record aggregate with a SELECTED type mark must construct
//! the record value, not collapse to a placeholder.
//!
//! Rule (LRM 1076 7.3.4/8.7): the type mark of a qualified expression is
//! resolved like any other name; `work.pkg.mark'(...)` names the same
//! declared type as the bare `mark` a use clause makes visible. hdlsim
//! resolved the mark through the bare-keyed types map only, missed the
//! selected spelling, and lowered the aggregate to a 32-bit X literal —
//! downstream record-typed decodes then returned X/0.0.
//!
//! Reference (Questa 2021.4): both forms decode to (4.0, 2.0).

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_selected_name_record_agg/selmark_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "selmark_tb",
            "--max-time",
            "10us",
            "--max-wall",
            "60s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn selected_name_qualified_record_aggregate_constructs_the_record() {
    let (stdout, stderr) = run_tb();
    let expected = "SEL_AGG=(4.000000e+00,2.000000e+00)";
    assert!(
        stdout.contains(expected),
        "a qualified record aggregate via a selected type mark must \
         construct the record value\nexpected substring: {expected}\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn bare_name_qualified_record_aggregate_stays_correct() {
    let (stdout, stderr) = run_tb();
    let expected = "BARE_AGG=(4.000000e+00,2.000000e+00)";
    assert!(
        stdout.contains(expected),
        "control: the bare-name qualified aggregate must keep constructing\n\
         expected substring: {expected}\n{}{}",
        stdout,
        stderr
    );
}
