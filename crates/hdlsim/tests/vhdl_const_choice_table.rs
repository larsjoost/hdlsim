//! Regression tests for named-choice constant tables over unconstrained
//! index subtypes and for `CONST'range` index constraints. Pre-fix, a
//! 2-D named table (`2 => (0, 0, 2, 1), ...`) folded to all zeros — the
//! const-aggregate path bailed on named choices without a textual decl
//! constraint — so every generate instance derived the same zero
//! constant; the row select folded with a 0-based low bound so `t(4)` of
//! a `2 to 9` table read the wrong row; and `CONST'range` in a signal
//! constraint resolved to width 1.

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

fn run(top: &str, file: &str) -> (String, String, bool) {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", top])
        .arg(fixture(file))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

#[test]
fn named_choice_table_folds_per_row_and_const_range_constraint_sizes() {
    let (stdout, stderr, ok) = run("genrow_table_tb", "vhdl_genrow_table_tb.vhd");
    assert!(ok, "expected exit 0\n{stdout}\n{stderr}");
    // The 2-D table's row select addresses from the type's low bound
    // (2 to 5): ROW4 = TABLE(4) is the third row, ROW5(3) its last cell.
    assert!(stdout.contains("ROW=8,3"), "{stdout}");
    // The 1-D named table's bounds come from its choices (2 to 6): the
    // named cells fold and `others` fills the gaps.
    assert!(stdout.contains("SPARSE=4,9,0"), "{stdout}");
    // `ROW4'range` sizes the signal from the constant's recorded dims
    // (4 elements): each generate instance writes its own element, and
    // the taps read q(tap-1) — q = "10000011" gives taps(2) = q(7) = '1'.
    assert!(
        stdout.contains("TAPS=0100") || stdout.contains("TAPS=0100"),
        "{stdout}"
    );
    assert!(!stderr.contains("local-slot write dropped"), "{stderr}");
}
