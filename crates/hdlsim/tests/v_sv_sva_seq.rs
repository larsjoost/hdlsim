//! SVA property/sequence syntax beyond the inline `|->`/`|=>` forms already
//! supported (see sva.rs): a NAMED property declaration used by
//! `assume property ... else $error(...)`, the sequence delay `##1`,
//! sequence functions `$rose`/`$fell`/`$stable`/`$past` inside properties,
//! and `cover property` (IEEE 1800-2017 16.x). Both properties hold in the
//! scenario, so the run must complete with no assertion failures.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: `R1 busy=0`, `DONE`,
//! exit 0, 0 errors, no assertion failures). hdlsim currently rejects the
//! file at parse time (`error[E0301]: unexpected token in module body` at
//! the property declaration, 29 errors, exit 1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn named_property_with_sequence_functions_and_assume_compiles() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_sv_sva_seq/tb_sva_seq.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_sva_seq"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "property declarations, ##1, $rose/$fell/$past, assume and cover must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 busy=0") && stdout.contains("DONE"),
        "the scenario must run to completion\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("assertion failed"),
        "both properties hold; no assertion may fail\n{stdout}{stderr}"
    );
}
