//! Integer exponentiation with a negative base (VHDL LRM 1076 §4.1 `**`).
//!
//! Rule: for an integer base with a non-negative integer exponent the
//! result is the mathematical power carried in the operand width; overflow
//! wraps two's-complement, so the low bits of the exact result stay
//! defined — a negative base with an odd exponent yields a negative result
//! of the correct magnitude ((-2)**15 = -32768, (-3)**3 = -27).
//!
//! Defect (fixed by this change): pow evaluated as an unsigned checked
//! product on the raw bit pattern with an all-ones overflow fallback, so
//! every overflowing pow — always, for a negative base — evaluated to -1:
//! (-2)**15 read as -1, and a design conversion chain whose negative clamp
//! carries `-2**(w-1)` returned -1 for every negative input (reference
//! simulator Questa 2021.4 computes the correct magnitudes on the same
//! fixture; the clamped design bench failed 158 checker rows that pass
//! there).

use std::path::PathBuf;
use std::process::Command;

fn run_top(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_neg_pow/neg_pow.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn negative_base_pow_rows() {
    let (stdout, stderr) = run_top("neg_pow_probe");
    for row in [
        "R1: -32768",      // -2**(16-1): the clamp expression's exact value
        "R2: -27",         // (-3)**3: negative base, odd exponent
        "R3: -2147483648", // -2**31 wraps at 32 bits
        "R4: 1073741824",  // 2**30: positive base unaffected
        "R5: 6745",        // in-range pass-through
        "R6: -3",          // small negative pass-through
        "R7: -32768",      // negative clamp: -2**(16-1), not -1
        "R8: 32767",       // positive clamp
        "R9: -12345",      // negative pass-through
    ] {
        assert!(
            stdout.contains(row),
            "negative-base pow must evaluate per the LRM\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("NEG_POW_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
