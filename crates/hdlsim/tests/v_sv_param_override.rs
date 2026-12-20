//! SV module parameter overrides must be honored — named `#(.DEPTH(7))` and
//! positional `#(9)` alike (IEEE 1800-2017 23.10.2 parameter value
//! assignment; 23.10.1 `#()` instantiation syntax). The child's initial
//! prints its elaborated DEPTH.
//!
//! **[EXPECTED-RED] intentionally red** — see PR body. Current hdlsim
//! silently drops BOTH override paths and elaborates the child on its
//! declared defaults (512), so both lines print 512. This was the root cause
//! of the xpm_memory_base all-devices spin: the vendor module ran entirely
//! on declared defaults (MEMORY_SIZE=2048 where the design passed 64).
//!
//! Questa 2021.4 ground truth: `POV tb.u_named DEPTH=7`,
//! `POV tb.u_pos DEPTH=9`, exit 0.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn named_and_positional_parameter_overrides_are_honored() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_param_override/tb_param_override.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args(["--no-cache", "run", "--top", "tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "the fixture must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("POV tb.u_named DEPTH=7"),
        "a named parameter override must be honored (got the declared default 512 instead)\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("POV tb.u_pos DEPTH=9"),
        "a positional parameter override must be honored (got the declared default 512 instead)\n{stdout}{stderr}"
    );
}
