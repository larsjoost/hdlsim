//! An element of a multi-dimensional array signal written through a
//! procedure's INOUT signal parameter reads back from the actual:
//! a signal parameter denotes the associated actual (LRM 4.2.1/15.9),
//! so every scheduled update lands on the actual's element at the
//! actual's own index mapping, and the writer — sensitive to the
//! actual — re-fires only on value changes (LRM 11.3/15.5.2).
//!
//! Reference (Questa 2021.4, `vsim -c` on both fixture tops, 0 errors):
//!   settle_probe:  AT5 row0(0,0)=1, AT25 row0=0101, FINAL row1=0101
//!   settle_direct: AT5 mat(0,0)=1, AT25 mat(1,1)=1
//!
//! Regressed (the parameter-local writes never reach the actual's
//! elements — element reads of the 1-D direct-write path are correct,
//! so this is the parameter forwarding, not the 2-D element path):
//!   settle_probe:  AT5 row0(0,0)=X, AT25 row0=XXXX, FINAL row1=XXXX
//!   settle_direct: identical to the reference (discriminator)

use std::path::PathBuf;
use std::process::Command;

fn run_top(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_proc_param_2d/settle_probe.vhd")
        .with_file_name(format!("{top}.vhd"));
    // Run from the workspace root: keeps the parse cache in one place for
    // all fixture tests. (A 2026-12-16 cwd-dependent builtin-library quirk
    // that once required this no longer reproduces — see note #49 item 3.)
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn proc_param_2d_element_writes_reach_the_actual() {
    let (stdout, stderr) = run_top("settle_probe");
    for row in [
        "AT5 row0(0,0)=1", // settled t=0 write via the parameter
        "AT25 row0=0101",  // the 20 ns update, read back per element
        "FINAL row1=0101", // second row, same actual
    ] {
        assert!(
            stdout.contains(row),
            "element writes through a procedure's INOUT signal parameter must land on the actual ({row})\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("FINAL"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn direct_2d_element_writes_settle() {
    let (stdout, stderr) = run_top("settle_direct");
    for row in ["AT5 mat(0,0)=1", "AT25 mat(1,1)=1"] {
        assert!(
            stdout.contains(row),
            "inline 2-D element writes must keep reading back ({row})\n{stdout}{stderr}"
        );
    }
    // The direct path also pins the event rule: the writer fires once at
    // initialization, once on the delta settle, once for the 20 ns change
    // and once for its settle — same-value rewrites are not events.
    assert!(
        stdout.contains("fires=4"),
        "same-value element rewrites must not re-fire the writer\n{stdout}{stderr}"
    );
}
