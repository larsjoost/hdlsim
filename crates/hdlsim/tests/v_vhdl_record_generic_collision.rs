//! A record-typed generic whose distinguishing bits sit above bit 64 keys
//! one parameter variant per distinct value: two instances of the same
//! entity binding different records with equal low 64 bits must each run
//! its own record. Truncating the variant key to `to_u64`'s low word
//! collides both bindings onto the first variant, so the second instance
//! silently runs the first instance's record.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn record_generic_variants_key_by_the_full_value() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_record_generic_collision/tb_record_generic_collision.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "fx_recvar",
            "--max-time",
            "30ns",
            "--max-wall",
            "10s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("RECVAR a=11111111"),
        "instance A must run its own record\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("RECVAR b=22222222"),
        "instance B must run its own record, not the colliding low-word winner\n{stdout}{stderr}"
    );
    assert!(
        out.status.success(),
        "both record-generic bindings must survive elaboration\n{stdout}{stderr}"
    );
}
