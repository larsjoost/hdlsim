//! Record-array element stores and reads must address the correct slot (bug 32).
//!
//! Rule (LRM 8.5/8.6, array element access): a store to `arr(k) := v` writes
//! element k, a read of `arr(k)` returns element k, for every element of a
//! record-typed array variable — the first store must not shadow the rest and
//! indexed reads must not collapse to element 0.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! E1 stores read 1,2,3,4 (hdlsim: 1,x,x,x), E2 element add = 3 (hdlsim: 1),
//! E3 loop field-sum = 10 (hdlsim: x), E4 indexed param read = 4 (hdlsim: 1),
//! E5 loop accumulate = 10 (hdlsim: x).

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_recarr");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--top", "tb_recarr"])
        .arg(dir.join("v_recarr_pkg.vhd"))
        .arg(dir.join("tb_recarr.vhd"))
        .current_dir(&dir)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn stdout_with_report_lines() -> String {
    let (stdout, _stderr) = run_tb();
    stdout
}

#[test]
fn record_array_element_access_addresses_each_element() {
    let stdout = stdout_with_report_lines();

    let e1 = stdout
        .lines()
        .find(|l| l.contains("E1 "))
        .expect("E1 report present");
    for (idx, want) in [
        "1.000000e+00",
        "2.000000e+00",
        "3.000000e+00",
        "4.000000e+00",
    ]
    .iter()
    .enumerate()
    {
        let needle = format!("a{}={}", idx, want);
        assert!(
            e1.contains(&needle),
            "element store {idx} must read {want}, got: {e1}"
        );
    }

    let e2 = stdout
        .lines()
        .find(|l| l.contains("E2 "))
        .expect("E2 report present");
    assert!(
        e2.contains("add=3.000000e+00,0.000000e+00"),
        "element reads as infix operands must add to 3.0, got: {e2}"
    );

    let e3 = stdout
        .lines()
        .find(|l| l.contains("E3 "))
        .expect("E3 report present");
    assert!(
        e3.contains("sum=1.000000e+01"),
        "loop field-sum over stored elements must be 10.0, got: {e3}"
    );

    let e4 = stdout
        .lines()
        .find(|l| l.contains("E4 "))
        .expect("E4 report present");
    assert!(
        e4.contains("last=4.000000e+00,0.000000e+00"),
        "whole-element param read must return the last element, got: {e4}"
    );

    let e5 = stdout
        .lines()
        .find(|l| l.contains("E5 "))
        .expect("E5 report present");
    assert!(
        e5.contains("acc=1.000000e+01,0.000000e+00"),
        "loop accumulate over element*aggregate must be 10.0, got: {e5}"
    );
}
