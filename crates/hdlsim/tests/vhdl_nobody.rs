//! Calls into bodiless (interface-only) subprogram stubs must warn.
//!
//! A subprogram declared without a body (spec-only packages, forward
//! declarations whose body never landed) lowers to an empty body whose
//! execution silently returns the return type's default value. The
//! silent wrong-answer is the failure mode that hid a whole census
//! family behind zeros: the kernel now latches a warning, once per
//! subprogram name, drained by the pump — for both call paths (the
//! function in expression position, the procedure in statement
//! position).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn bodiless_call_warns_for_function_and_procedure() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_nobody_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_nobody"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    // A warning is not a failure: the run still exits 0.
    assert!(
        out.status.success(),
        "expected exit 0\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("warning: subprogram 'compute_scale_factor' has no body"),
        "the bodiless function call must warn\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("warning: subprogram 'load_config' has no body"),
        "the bodiless procedure call must warn\n{}{}",
        stdout,
        stderr
    );
    // Once per name: exactly one warning line each, even though the
    // latch accumulates a count.
    assert_eq!(
        stdout
            .matches("warning: subprogram 'compute_scale_factor' has no body")
            .count(),
        1,
        "one warning per subprogram name\n{}{}",
        stdout,
        stderr
    );
    assert_eq!(
        stdout
            .matches("warning: subprogram 'load_config' has no body")
            .count(),
        1,
        "one warning per subprogram name\n{}{}",
        stdout,
        stderr
    );
}
