//! Vector multiply widens to the sum of the operand widths (numeric_std
//! `"*"` returns `unsigned/signed(L'LENGTH + R'LENGTH)`), so the full
//! product survives into reads of the result. The kernel previously
//! truncated the product to the wider operand width, corrupting every
//! datapath that multiplies full-scale operands and then reads high bits
//! of the product (e.g. a 20×20-bit product read via `mul(0)`/`mul(1 to 20)`).
//!
//! Each case computes a product whose true value exceeds 2²⁰ and fits in
//! `integer` (< 2³¹), so `to_integer` of the result pins the widening
//! exactly: 40000 × 40000 = 1600000000, not the mod-2²⁰ residue 921600.
//!
//! Layout: one design per direction/width shape; each assertion demands
//! the numeric_std-exact product, so a clean run proves every shape.

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

/// One temp tree per test: cwd holds the source, passed explicitly.
fn setup(tag: &str) -> PathBuf {
    let work = std::env::temp_dir().join(format!("hdlsim_mulwid_{}_{}", tag, std::process::id()));
    fs::create_dir_all(&work).expect("create work dir");
    work
}

/// Entity whose sequential process evaluates `body` after 1 ns.
fn write_src(work: &Path, tag: &str, decls: &str, body: &str) {
    let src = format!(
        r#"library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity mulwchk is
end entity;

architecture sim of mulwchk is
{decls}
begin
  main : process
  begin
    wait for 1 ns;
{body}
    wait;
  end process;
end architecture;
"#,
        decls = decls,
        body = body,
    );
    fs::write(work.join(format!("{tag}.vhd")), src).expect("write source");
}

/// Run `mulwchk`; returns (exit ok, combined output).
fn run(work: &Path, tag: &str) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .current_dir(work)
        .arg("--no-cache")
        .args(["run", "--no-aot", &format!("{tag}.vhd"), "--top", "mulwchk"])
        .args(["--max-time", "100ns", "--no-color"])
        .output()
        .expect("hdlsim runs");
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// The report line carries the computed value; require the exact product.
fn expect_report(out: &str, expected: &str) {
    assert!(
        out.contains(expected),
        "expected `{expected}` in output:\n{out}"
    );
}

/// Ascending `unsigned` × itself: the product exceeds the operand width.
#[test]
fn unsigned_ascending_mul_keeps_full_product() {
    let work = setup("asc");
    write_src(
        &work,
        "asc",
        "  signal a : unsigned(0 to 19) := to_unsigned(40000, 20);",
        "    report \"p=\" & integer'image(to_integer(a * a));",
    );
    let (ok, out) = run(&work, "asc");
    assert!(ok, "run failed:\n{out}");
    expect_report(&out, "p=1600000000");
}

/// Descending `unsigned` × itself: same widening on the common direction.
#[test]
fn unsigned_descending_mul_keeps_full_product() {
    let work = setup("desc");
    write_src(
        &work,
        "desc",
        "  signal a : unsigned(19 downto 0) := to_unsigned(40000, 20);",
        "    report \"p=\" & integer'image(to_integer(a * a));",
    );
    let (ok, out) = run(&work, "desc");
    assert!(ok, "run failed:\n{out}");
    expect_report(&out, "p=1600000000");
}

/// Mixed widths (8 × 24): the product width is the sum, not the max.
#[test]
fn mixed_width_mul_keeps_full_product() {
    let work = setup("mix");
    write_src(
        &work,
        "mix",
        "  signal a : unsigned(0 to 7) := to_unsigned(200, 8);\n  signal b : unsigned(23 downto 0) := to_unsigned(60000, 24);",
        "    report \"p=\" & integer'image(to_integer(a * b));",
    );
    let (ok, out) = run(&work, "mix");
    assert!(ok, "run failed:\n{out}");
    expect_report(&out, "p=12000000");
}

/// `signed` × `signed`: the widening applies with sign extension —
/// (-40000) × (-40000) = 1600000000, and the sign-extended reading of the
/// truncated 20-bit product would be negative.
#[test]
fn signed_mul_keeps_full_product() {
    let work = setup("sgn");
    write_src(
        &work,
        "sgn",
        "  signal a : signed(0 to 19) := to_signed(-40000, 20);",
        "    report \"p=\" & integer'image(to_integer(a * a));",
    );
    let (ok, out) = run(&work, "sgn");
    assert!(ok, "run failed:\n{out}");
    expect_report(&out, "p=1600000000");
}
