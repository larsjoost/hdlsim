//! Regression tests for the stdlib to_bitvector dispatch path and
//! attribute-range locals over shape-bound formals. Pre-fix, std_ulogic's
//! MVL9 enum declaration overrode the builtin 1-bit metabit scalar (the
//! stdlib's own functions lowered 4-bit formals and `to_bitvector`'s
//! `'range` loop computed `s'length / 4`), an `s'range`-constrained local
//! fell back to raw low-aligned addressing (reversed returns), and the
//! local's dynamic width ignored the local's own element width (writes
//! past the first element dropped).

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
fn case_over_stdlib_to_bitvector_and_shape_bound_range_locals() {
    let (stdout, stderr, ok) = run("tbv_case_tb", "vhdl_tbv_case_tb.vhd");
    assert!(ok, "expected exit 0\n{stdout}\n{stderr}");
    // The stdlib to_bitvector body runs: s'length is 2 inside it, so the
    // CASE over `to_bitvector(s1 & s2)` resolves "01" (pair 0 to 1 of the
    // ascending concat) and picks the matching arm, never X.
    assert!(stdout.contains("Q1='1'"), "{stdout}");
    // The to_bitvector return follows the source's order: element 0 is the
    // leftmost source element, so the inverter sees '0' for "01" and
    // reports '1'.
    assert!(stdout.contains("Q2='1'"), "{stdout}");
    // Attribute-range local of a different element width: the element
    // writes land inside the slot (the dynamic width scaled by the
    // local's element width — the pre-fix run drops every write past the
    // first with a "local-slot write dropped" warning). The element
    // VALUES are not asserted yet: whole-element assigns return shifted
    // elements and field writes read X — the ret-slot/caller element
    // addressing for different-width array locals is a separate residual.
    assert!(!stderr.contains("local-slot write dropped"), "{stderr}");
}
