//! Array aggregates may use DYNAMIC index choices. LRM 1076-1993 7.3.2.2 /
//! 1076-2008 9.3.3: in an array aggregate the choices may be any expression
//! of the index subtype; local staticness is only required when the
//! aggregate must determine the subtype itself (e.g. an unconstrained
//! context). When the target subtype is constrained — here by the variable
//! declaration — a choice may be a formal parameter, a local variable, or
//! an arbitrary expression evaluated at run time.
//!
//! This shape occurs constantly in vendor VHDL: sizing tables built as
//! (addr_width => '1', OTHERS => '0') inside parameter functions.
//!
//! Bug being pinned (found running the memory_component all-devices tb,
//! which died at t=0 with `C_ADDR_WIDTH = 0 is not larger than zero` in
//! three instances): hdlsim evaluates an aggregate element whose index
//! choice is non-static as if the OTHERS choice covered it — the '1' never
//! lands and the whole aggregate reads as zero. Static index choices and
//! dynamic VALUES on static choices work; every non-static CHOICE drops.
//!
//! Questa 2021.4 ground truth (`vcom` + `vsim -c "run 1ns; quit -f"`, fresh
//! dir): `R1 literal idx = 256`, `R2 param idx = 256`, `R3 local idx = 256`,
//! `R4 expr idx = 256`, `R5 dyn value = 256`, exit 0, 0 compile errors.
//! hdlsim today prints 0 for R2/R3/R4 (R1/R5 pass).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn vhdl_aggregate_dynamic_index_choices_evaluate() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_agg_dyn_choice/agg_dyn_choice_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "agg_dyn_choice_tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "aggregate with dynamic index choices must run to completion\n{stdout}{stderr}"
    );
    for row in [
        "R1 literal idx = 256",
        "R2 param idx = 256",
        "R3 local idx = 256",
        "R4 expr idx = 256",
        "R5 dyn value = 256",
        "DONE",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
}
