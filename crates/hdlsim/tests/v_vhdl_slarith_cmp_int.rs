//! ieee.std_logic_arith relational comparisons between an UNSIGNED
//! variable and an INTEGER constant must match the reference simulator's
//! semantics (a conv_integer-style comparison). LRM 1076-1993: the
//! package's operator set is vendor-defined, but hdlsim must reproduce
//! the reference implementation's results, because vendor RTL (here: the
//! dram_fifo_controller flow control,
//! `address_difference_flow_control_i >= C_RX_FULL_SIZE`) depends on it.
//!
//! Original EXPECTED-RED bug spec (reference = Questa 2021.4 on the same
//! fixture; 8-bit left operand fc = 0):
//! - A1 `fc >= K_LIT(248)` (named constant): reference FALSE, hdlsim
//!   TRUE — the constant is re-encoded into the left operand's width
//!   (with sign interpretation) before comparing, so 0 >= 248 evaluates
//!   TRUE. This latched the vendor flow-control to "full" at the first
//!   clock and deadlocked the DDR write path (the tx_fifo "Almost full
//!   counter is zero, but there is data in the FIFO" assertion storm in
//!   the all-devices acceptance run).
//! - A2 `fc >= K_EXPR(248)` (folded `2**8-8`): same divergence.
//! - B1 9-bit left operand vs 256: reference FALSE, hdlsim TRUE.
//! - C1 `fc < K_LIT`: reference TRUE, hdlsim FALSE.
//! - Controls A3 (`>= 256` on an 8-bit left — the reference wraps the
//!   inline literal, both simulators agree TRUE), A4 (120), C2 (`=`),
//!   C3 (`<=`), D1 (`>= 0`) passed before the fix.

use std::path::PathBuf;
use std::process::Command;

fn run() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_slarith_cmp_int/tb_slarith_cmp_int.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_slarith_cmp_int"])
        .arg(&f)
        .args(["--max-time", "100ns", "--max-wall", "30s"])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (stdout, stderr, out.status.code())
}

#[test]
fn vhdl_slarith_unsigned_vs_integer_constant_matches_reference() {
    let (stdout, stderr, code) = run();
    for row in [
        "A1: ok",
        "A2: ok",
        "A3: FULL",
        "A4: ok",
        "B1: ok",
        "C1: ok",
        "C2: ok",
        "C3: ok",
        "D1: ok",
        "SLARITH_CMP_INT_PASS",
    ] {
        assert!(
            stdout.contains(row),
            "expected {row} in the transcript\n{stdout}{stderr}"
        );
    }
    assert_eq!(code, Some(0), "run must exit 0\n{stdout}{stderr}");
}
