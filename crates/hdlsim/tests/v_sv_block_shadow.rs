//! A block-local variable in a named block is a fresh object of the block's
//! scope and must shadow the module-scope signal of the same name
//! (IEEE 1800-2017 6.21 scope rules; 13.3.1 named blocks). The loop then
//! runs 0..64 in 32-bit storage and the module reg keeps its value.
//!
//! **[EXPECTED-RED] intentionally red** — see PR body. Current hdlsim binds
//! the block-local to the 1-bit module reg; the loop wraps 1->0 under the
//! still-true `busy < 64` test and the process spins 0,1,0,1 until the
//! interpreter step limit kills the run at t=0. This is the minimal shape of
//! the xpm_memory_base `init_zeroes` spin that blocked the all-devices run.
//!
//! Questa 2021.4 ground truth: `SHAD busy=0`, `SHAD busy=1`, `SHAD busy=2`,
//! `SHAD EXIT busy=64`, `SHAD MODULE busy=0`, exit 0.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn block_local_integer_shadows_same_named_module_reg() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_block_shadow/tb_block_shadow.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        // Bounded: the current defect spins the interpreter; --max-wall turns
        // the hang into a fast fail instead of a CI timeout.
        .args(["--no-cache", "run", "--top", "tb", "--max-wall", "10s"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "block-local integer must shadow the same-named module reg; the loop must complete\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("SHAD EXIT busy=64"),
        "the block-local counter must run 0..64 in its own 32-bit storage\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("SHAD MODULE busy=0"),
        "the module-scope reg must keep its pre-loop value (the shadowed name never touches it)\n{stdout}{stderr}"
    );
}
