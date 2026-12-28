//! ieee.std_logic_1164's IS_X must be declared with the LRM semantics for
//! std_ulogic and std_ulogic_vector. LRM 1076-1993 (package std_logic_1164)
//! declares `function IS_X (s : std_ulogic) return boolean` and
//! `function IS_X (s : std_ulogic_vector) return boolean`; IS_X returns
//! TRUE iff any element of s is 'X', FALSE for clean '0'/'1' values.
//!
//! hdlsim's embedded std_logic_1164 subset omits IS_X, and (per the
//! v_vhdl_undef_fn_call spec) the unresolved call silently evaluates to an
//! unknown. Vendor RTL in scope (a BRAM clear FSM) guards its wrap
//! detection with `... AND NOT IS_X(...)`, so the missing function stalls
//! the FSM forever: done never asserts and the unit's initialization_done
//! never rises (the dram_payload_retransmit_fifo acceptance wall).
//!
//! Original EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture):
//! - R1 `is_x('1')`: reference false, hdlsim 'x' (unknown).
//! - R2 `is_x('X')`: reference true, hdlsim 'x'.
//! - R3 `is_x("11111")`: reference false, hdlsim 'x'.
//! - R4 `is_x("1X011")`: reference true, hdlsim 'x'.
//! - R5 the dpram-style clear FSM (IS_X-guarded wrap detection) completes:
//!   reference done='1', hdlsim done='0' (the FSM wraps forever).

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_is_x_semantics/tb_is_x_semantics.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_is_x_semantics"])
        .arg(&f)
        .args(["--max-time", "2us", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn is_x_semantics_match_the_reference() {
    let (stdout, stderr, code) = run();
    for row in [
        "R1: is_x('1')=false",
        "R2: is_x('X')=true",
        "R3: is_x(\"11111\")=false",
        "R4: is_x(\"1X011\")=true",
        "R5: fsm done='1'",
        "IS_X_SEMANTICS_PASS",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}
