//! Regression tests for record types: `type t is record … end record;` lowers
//! to a flat vector, `r.field` selects a field slice (read and write), and
//! named aggregates `(field => value, …)` are ordered by declaration.
//! (Named associations previously failed to *parse*.)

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
fn record_fields_check_and_simulate() {
    let f = fixture("vhdl_record_tb.vhd");
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb_record"])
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
    assert!(stdout.contains("PASS: vhdl record fields"), "{}", stdout);
    assert!(!stderr.contains("E0401"), "{}", stderr);
}

/// LRM 1076 §14.4.2: an uninitialized enumeration reads as its leftmost
/// literal (position 0), on bare enum signals and on enum fields of
/// (nested) record signals alike. Designs guard on the leftmost literal,
/// so an X instead silently skips the intended branch.
#[test]
fn enum_default_init_reads_leftmost_literal() {
    let f = fixture("vhdl_enum_default_init_tb.vhd");
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "enum_default_init_tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "run failed:\n{stdout}");
    assert!(stdout.contains("s_flat=0"), "{stdout}");
    assert!(stdout.contains("s_rec.unit=0"), "{stdout}");
    assert!(stdout.contains("s_o.value.unit=0"), "{stdout}");
    assert!(stdout.contains("eq: v=unknown"), "{stdout}");
}

/// A port association whose actual is a record field (`q => r.unit`)
/// elaborates to a hidden bridge signal plus a copy assign. The bridge's
/// initial value mirrors the actual's own default — an X-defaulted bridge
/// injects a t=0 transient that same-delta readers observe as X.
#[test]
fn port_field_actual_bridge_starts_at_the_actual_default() {
    let f = fixture("vhdl_port_field_bridge_tb.vhd");
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "port_field_bridge_tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "run failed:\n{stdout}");
    // Same-delta read: the bridge's mirrored init (field default = pos 0).
    assert!(stdout.contains("t0_pos=0"), "{stdout}");
    // After the copy lands: the driven value (radians = pos 1).
    assert!(stdout.contains("t1_pos=1"), "{stdout}");
    // The plain (non-field) out port works in the same run.
    assert!(stdout.contains("t1_qd=1"), "{stdout}");
}

/// A constant declared with a record subtype constraint
/// (`t_rec(f(31 downto 0), …)`) must preserve the aggregate values in
/// each constrained field — the unconstrained type's field widths (1 bit)
/// previously truncated the constant and every field select.
#[test]
fn record_subtype_constraint_preserves_constant_fields() {
    let f = fixture("vhdl_record_subtype_const_tb.vhd");
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb_rec_subtype"])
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
    assert!(
        stdout.contains("PASS: vhdl record subtype constraint"),
        "{}",
        stdout
    );
}
