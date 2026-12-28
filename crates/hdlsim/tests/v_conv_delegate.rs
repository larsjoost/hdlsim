//! One-argument type conversion actuals must bind their overload by the
//! conversion's TARGET type mark (LRM 1076-1993 §7.3.5, §8.6).
//!
//! Rule: a conversion such as `signed(d)` passes its operand through
//! bit-identically, so `f(signed(d))` is a call whose actual's type mark is
//! `signed` — the signed-formal overload must be picked. This holds both
//! for a direct call and for the delegate a vector-formal overload's body
//! makes: `cvp(signed(d))` inside the unsigned-formal body must pick the
//! signed overload, not re-enter the unsigned one (which would recurse
//! forever and trip the call-depth guard).
//!
//! Regression context: the conversion-type-mark whitelist recognized
//! std_logic_vector/std_ulogic_vector/unsigned/bit_vector but omitted
//! `signed`, so a signed conversion's mark walked through to the operand
//! (`unsigned`) and the delegate call re-entered its own overload. The
//! design's phase-conversion chain (real → unsigned-body → signed-delegate)
//! stopped the simulation at t=0 with a call-depth guard after the operator
//! overload fix made the first-level dispatch type-correct.
//!
//! Reference: Questa 2021.4 on the same fixture reports REAL_V=3.5,
//! UNS_V=42, SUV_V=42, SGN_V=-86 and exits clean.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_conv_delegate/tb_conv_delegate.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_conv_delegate"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn conversion_delegate_picks_the_target_type_overload() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("REAL_V=3.500000e+00"),
        "real-formal overload must handle a real literal\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("UNS_V=4.200000e+01"),
        "an unsigned constant actual must pick the unsigned overload, whose \
         signed(d) delegate must pick the signed overload\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("SUV_V=4.200000e+01"),
        "a std_ulogic_vector constant actual must delegate through \
         signed(d) to the signed overload\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("SGN_V=-8.600000e+01"),
        "a signed constant actual must pick the signed overload and read \
         its signed value\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS"),
        "the process must run to completion without a call-depth guard stop\n{}{}",
        stdout,
        stderr
    );
}
