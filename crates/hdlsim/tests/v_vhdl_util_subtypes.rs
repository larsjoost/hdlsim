//! The IEEE 1076.2-1996 std_logic_1164 utility subtypes `UX01`, `UX01Z`,
//! `X01`, `X01Z` resolve and behave as resolved scalar subtypes of
//! std_ulogic (signal/variable objects, scalar ops, `image` attribute).
//! Vendor packages (Synopsys/Vivado std_logic_misc's AND_REDUCE/OR_REDUCE
//! family) declare their results as `UX01`.
//!
//! Bug being pinned (found running the memory_component all-devices tb):
//! hdlsim's embedded std_logic_1164 declared only `std_logic`, so the
//! vendor std_logic_misc package failed with `error[E0401]: unknown type
//! 'ux01'` (401 occurrences) and never provided `and_reduce`.
//!
//! Questa 2021.4 ground truth (`vcom` + `vsim -c "run 1ns; quit -f"`, fresh
//! dir): `R1 r='1'`, `R2 r='0'`, `R3 r='1'`, `R4 r='1'`, `DONE`, exit 0, 0
//! compile errors. hdlsim must match all four rows and DONE.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn std_logic_1164_utility_subtypes_resolve() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_util_subtypes/util_subtypes_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "util_subtypes_tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "ux01/x01/ux01z/x01z must resolve as subtypes and support scalar ops\n{stdout}{stderr}"
    );
    for row in ["R1 r='1'", "R2 r='0'", "R3 r='1'", "R4 r='1'", "DONE"] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
}
