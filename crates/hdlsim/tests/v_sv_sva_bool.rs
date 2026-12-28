//! Top-level boolean operators (`&&`, `||`) in concurrent-assert properties
//! — as the antecedent of `|->` and as the consequent boolean layer (IEEE
//! 1800-2017 16.7: property_expr and sequence_expr both reduce to
//! bool_expr chains). Vendor XPM memory models assert shapes like
//! `ena && enb |-> !((addra == addrb) && |(wea & web))`.
//!
//! Bug being pinned (found compiling the vendor XPM xpm_memory.sv): hdlsim
//! parsed the antecedent only at bitwise-or precedence and abandoned the
//! property at `&&` (`error[E0301]: expected `)` to close the property`,
//! cascading into 1652 errors for xpm_memory.sv). The `|` binop fallback
//! also consumed the `|` of `|->` when a boolean chain reached it, so the
//! property grammar now continues `&&`/`||` chains and `parse_binops` leaves
//! a `|` directly followed by `- >` for the property layer.
//!
//! Questa 2021.4 ground truth (`vlog -sv` + `vsim -c "run 100ns; quit -f"`,
//! fresh dir): `R1 x=0a y=03`, `R2 x=0f y=11`, `DONE`, exit 0, 0 compile
//! errors, no assertion failures. hdlsim must match the R rows and DONE.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn boolean_layer_concurrent_asserts_compile_and_hold() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_sva_bool/tb_sva_bool.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_sva_bool"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "`a && b |-> c`, `a |-> c && b`, `a |-> c || b` and the combined reduction shape must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 x=0a y=03")
            && stdout.contains("R2 x=0f y=11")
            && stdout.contains("DONE"),
        "the scenario must run to completion\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("assertion failed") && !stdout.contains("collision"),
        "every property holds; no assertion may fail\n{stdout}{stderr}"
    );
}
