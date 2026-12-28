//! The suspend-walk memo's dependence set must be transitive through a
//! nested memo hit.
//!
//! Regression shape: query A memoizes `m` with consulted = {m, stub x};
//! query B's walk of `f` hits the memoized `m`, and without the hit-path
//! union f's entry records no dependence on x. Registering x's body then
//! leaves f's stale entry alive and a later site folds with the stub's
//! default (0) instead of the registered body's value (1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn memo_hit_union_keeps_the_dependence_transitive() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_suspstale_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_suspstale"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "expected exit 0\n{}{}",
        stdout,
        stderr
    );
    // The post-mutation site must see the real x body (kernel reals print
    // bare, but this is an integer image).
    assert!(
        stdout.contains("TOBS=1"),
        "the post-mutation fold must use the registered x body\n{}{}",
        stdout,
        stderr
    );
}
