//! Overload resolution in the elaboration-time constant fold must honor
//! VHDL's lack of implicit integer<->real conversion.
//!
//! Rule (IEEE 1076-2008 4.3.3/9.3.1): with same-name overloads
//! `f(x : real)` and `f(x : integer; v : boolean := false)`, a call
//! `f(A * B)` over two positive constants resolves to the INTEGER
//! overload. The const-eval computes the multiply in a widened 64-bit
//! representation (an internal overflow guard mirroring the simulator's
//! signed multiply), but the widened value is still an integer value: it
//! must not bind the 64-bit `real` formal on an exact width match and run
//! the real body on the raw bit pattern.
//!
//! Reference (Questa 2021.4 on the same fixture): R1: 6, R2: 25, R3: 2,
//! CE_OVERLOAD_REAL_DONE, 0 errors.
//!
//! Census context: the sin-lut design's
//! `C_PHASE_WIDTH := log2(G_LUT_SIZE * C_FLOAT_SIN_LUT_REDUCTION)` never
//! folded (the real overload absorbed the widened integer call and the
//! fold failed), the generic actual derived from it dropped out of the
//! module-variant key, the exp_lut's phase port collapsed to width 1,
//! and the DUT's sin output froze.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_ce_overload_real/ce_overload_real.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "ce_overload_real_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn ce_overload_real_picks_integer_overload_for_widened_call() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R1: 6"),
        "f(C_SIZE * C_FACT) over positive constants must resolve to the \
         integer overload (6), not run the real body on the widened \
         integer bit pattern\n{stdout}{stderr}"
    );
}

#[test]
fn ce_overload_real_controls() {
    let (stdout, stderr) = run_tb();
    for row in ["R2: 25", "R3: 2", "CE_OVERLOAD_REAL_DONE"] {
        assert!(
            stdout.contains(row),
            "control row {row} must pass\n{stdout}{stderr}"
        );
    }
}
