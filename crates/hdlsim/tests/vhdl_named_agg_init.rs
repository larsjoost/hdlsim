//! Regression test: named-index aggregate initializers —
//! `(idx => '1', others => '0')` — must place the chosen value at the named
//! element and fill the rest from OTHERS, for signal initializers (both
//! range directions) and constants. The generic fold replicated the OTHERS
//! value across the whole vector, so the init silently became all-'0'.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

#[test]
fn named_index_aggregate_initializer_places_choice() {
    let f = fixture("vhdl_named_agg_init_tb.vhd");
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "named_agg_init_tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    // Chosen elements fold to their own value (not the OTHERS default);
    // a spot check per shape guards the element→bit mapping.
    assert!(stdout.contains("cv(1)='1'"), "{}", stdout);
    assert!(stdout.contains("cv(2)='0'"), "{}", stdout);
    assert!(stdout.contains("sv(0)='1'"), "{}", stdout);
    assert!(stdout.contains("sv(1)='0'"), "{}", stdout);
    assert!(stdout.contains("su(2)='1'"), "{}", stdout);
    assert!(stdout.contains("su(0)='0'"), "{}", stdout);
}
