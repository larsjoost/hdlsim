//! A subprogram formal whose name collides with a design-wide (package)
//! function shadows it for indexed field chains (LRM 10.3): inside a
//! subprogram whose formal is `slot`, `slot(i).link.kind` is the formal's
//! three-level record chain, never the package function.
//!
//! Regressed: the selected-chain walker refused every root matching a
//! visible function name, so the shape fell to the legacy per-shape
//! handlers (index + one field only) and the trailing `.kind` raised
//! `unknown identifier 'kind'` at compile time.
//!
//! Reference (Questa 2021.4_3, `vsim -c` on this exact fixture):
//! R1: kind=main_k, R2: kind=none_k — Errors: 0, Warnings: 0.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn indexed_field_chain_walks_a_formal_shadows_fn() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_chain_shadows_fn/tb_chain_shadow.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "chain_shadow_probe",
            "--max-time",
            "10ns",
            "--max-wall",
            "10s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("R1: kind=main_k"),
        "the shadowed formal's indexed field chain must read its own elements\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R2: kind=none_k"),
        "the package function must stay callable under the shadow\n{stdout}{stderr}"
    );
    assert!(
        out.status.success(),
        "compile must not raise `unknown identifier 'kind'` on the chain\n{stdout}{stderr}"
    );
}
