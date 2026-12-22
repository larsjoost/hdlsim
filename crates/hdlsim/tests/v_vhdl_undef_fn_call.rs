//! A call to an undefined function must be an analysis error, not a
//! silently-unknown value. LRM 1076-1993 10.3: a function call resolves
//! against visible declarations; no matching declaration means the
//! analysis fails. The reference simulator reports (vcom-1136) "Unknown
//! identifier" at compile time; hdlsim accepts the unit with zero
//! diagnostics and evaluates the call to an unknown value.
//!
//! Found while diagnosing the dram_payload_retransmit_fifo acceptance
//! wall: the vendor BRAM clear FSM calls ieee.std_logic_1164's IS_X,
//! which hdlsim's embedded library subset does not declare; the silent
//! unknown made the wrap condition never fire and the unit test stalled
//! waiting for initialization_done forever.
//!
//! Original EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture):
//! - Reference: `** Error: (vcom-1136) Unknown identifier
//!   "totally_undefined_fn".` at analysis, exit nonzero.
//! - hdlsim: `hdlsim check` reports "ok (... 0 diagnostics)", exit 0.
//!
//! The test asserts analysis FAILS and names the identifier.

use std::path::PathBuf;
use std::process::Command;

fn check() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_undef_fn_call/tb_undef_fn_call.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["check"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn undefined_function_call_is_an_analysis_error() {
    let (stdout, stderr, code) = check();
    assert_ne!(
        code,
        Some(0),
        "an undefined function call must fail analysis\n{stdout}{stderr}"
    );
    let both = format!("{stdout}{stderr}");
    assert!(
        both.contains("totally_undefined_fn"),
        "the diagnostic must name the unresolved function\n{both}"
    );
}
