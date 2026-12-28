//! Regression test: an integer-class signal without an initializer takes
//! its subtype's left bound (LRM 14.4.2) — `natural` 0, `positive` 1, a
//! `range A to/downto B` constraint the bound written first (A), plain
//! `integer` integer'LEFT. Integers have no metavalue, so the previous X
//! default poisoned every `idx <= idx + 1` counter (X+1 stays X): the math
//! design's log_add_log checker indexed its expected-value table with a
//! stuck X and every vector failed while the DUT output was correct.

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

/// Un-initialized integer-class signals start at their subtype's left bound
/// and advance through arithmetic that would stay X under an X default.
#[test]
fn integer_signal_defaults_to_subtype_left_bound() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb",
            "--max-time",
            "100ns",
            "--max-wall",
            "30s",
        ])
        .arg(fixture("vhdl_integer_default_init_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "integer defaults must be the left bound, run said:\n{stdout}"
    );
    assert!(stdout.contains("cnt0=0"), "{stdout}");
    assert!(stdout.contains("pos0=1"), "{stdout}");
    assert!(stdout.contains("rng0=5"), "{stdout}");
    assert!(stdout.contains("desc0=7"), "{stdout}");
    assert!(stdout.contains("int0_neg=true"), "{stdout}");
    assert!(stdout.contains("cnt2=1"), "{stdout}");
    assert!(stdout.contains("pos2=2"), "{stdout}");
    assert!(stdout.contains("rng2=6"), "{stdout}");
    assert!(stdout.contains("desc2=6"), "{stdout}");
    assert!(!stdout.contains("=x"), "{stdout}");
}
