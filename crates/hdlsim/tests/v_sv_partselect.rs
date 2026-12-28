//! Indexed part-select with a computed base — `sel[(i*W)-1 -: W]` and
//! `sel[i*W +: W]` (IEEE 1800-2017 11.5.1). The base of an indexed
//! part-select is any integral expression; only width must be constant.
//! A constant base (`sel[3 -: 2]`) already parses — this pins the
//! arithmetic-base form that vendor generated code uses everywhere.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: `R1 window=8921cdef`,
//! `R2 nib=cb`, `DONE`, exit 0). hdlsim currently rejects the file at parse
//! time (`error[E0301]: expected ':' in the indexed part-select` at the
//! computed base, 9 errors, exit 1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn indexed_part_select_with_computed_base_selects_the_window() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_partselect/tb_partselect.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_partselect"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "computed-base indexed part-selects must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 window=8921cdef") && stdout.contains("R2 nib=cb"),
        "part-selects must address the bits [(i*W)-1 -: W] / [i*W +: W]\n{stdout}{stderr}"
    );
}
