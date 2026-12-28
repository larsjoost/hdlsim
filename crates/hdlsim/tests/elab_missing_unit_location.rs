//! The unknown-design-unit elaboration error names the instantiation site:
//! `design unit 'x' not found … (required at file:line:col)` points at the
//! statement that requires the unit, so a missing child is debuggable from
//! the message alone. Covers the VHDL and Verilog lowering paths (the Verilog
//! Inst node's span includes leading trivia — the location must anchor on the
//! first real token), the nested two-file case (the site is in the child's
//! file, not the top's), and the `deps` W0601 warning. One temp file per test
//! (unique names): the tests run in parallel and share `std::env::temp_dir()`.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn tmp(name: &str, content: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("hdlsim_elabloc_{}_{}", std::process::id(), name));
    std::fs::write(&p, content).unwrap();
    p
}

/// VHDL: the error's required-at clause is the instantiation statement.
#[test]
fn vhdl_missing_unit_error_names_the_instantiation_site() {
    let f = tmp(
        "tb1.vhd",
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity tb is\nend entity;\n\narchitecture sim of tb is\n  signal a : std_logic := '0';\nbegin\n  u_dut : entity work.gone port map ( a => a );\nend architecture;\n",
    );
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb", f.to_str().unwrap()])
        .output()
        .expect("runs");
    assert!(!out.status.success(), "elaboration must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("_tb1.vhd:10:3)"),
        "no instantiation site in: {}",
        stderr
    );
}

/// Verilog: same clause, anchored on the instantiation itself even though a
/// comment sits directly above (the Inst node's span starts at the leading
/// trivia).
#[test]
fn verilog_missing_unit_error_names_the_instantiation_site() {
    let f = tmp(
        "tb2.v",
        "module tb;\n  reg a = 0;\n  wire y;\n\n  // a comment directly above the instantiation\n  gone u_dut (.a(a), .y(y));\nendmodule\n",
    );
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb", f.to_str().unwrap()])
        .output()
        .expect("runs");
    assert!(!out.status.success(), "elaboration must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("_tb2.v:6:3)"),
        "no instantiation site in: {}",
        stderr
    );
}

/// Nested design: the missing unit is instantiated by the child (`mid`), so
/// the required-at site is in the child's file, not the top's.
#[test]
fn nested_missing_unit_points_at_the_child_instantiation() {
    let mid = tmp(
        "mid3.vhd",
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity mid is\n  port ( a : in std_logic );\nend entity;\n\narchitecture rtl of mid is\nbegin\n  u_gone : entity work.gone port map ( a => a );\nend architecture;\n",
    );
    let tb = tmp(
        "tb3.vhd",
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity tb is\nend entity;\n\narchitecture sim of tb is\n  signal a : std_logic := '0';\nbegin\n  u_mid : entity work.mid port map ( a => a );\nend architecture;\n",
    );
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb",
            tb.to_str().unwrap(),
            mid.to_str().unwrap(),
        ])
        .output()
        .expect("runs");
    assert!(!out.status.success(), "elaboration must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("_mid3.vhd:10:3)"),
        "child instantiation site missing in: {}",
        stderr
    );
    assert!(
        !stderr.contains("_tb3.vhd:10:3)"),
        "site must be the child's, not the top's: {}",
        stderr
    );
}

/// On-demand resolution: only the top file is on the command line, the child
/// resolves by project search, and its own child stays unresolvable — the
/// bulk missing-target pass runs after that successful resolve and must skip
/// the unresolvable grandchild instead of aborting with the bare resolver
/// message (which drops the requirement site the flatten would report).
#[test]
fn bulk_resolve_pass_does_not_hide_the_requirement_site() {
    let dir = std::env::temp_dir().join(format!("hdlsim_elabloc_bulk_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tb = dir.join("tb.vhd");
    std::fs::write(
        &tb,
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity tb is\nend entity;\n\narchitecture sim of tb is\n  signal a : std_logic := '0';\nbegin\n  u_mid : entity work.mid port map ( a => a );\nend architecture;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("mid.vhd"),
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity mid is\n  port ( a : in std_logic );\nend entity;\n\narchitecture rtl of mid is\nbegin\n  u_gone : entity work.gone port map ( a => a );\nend architecture;\n",
    )
    .unwrap();
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb", "tb.vhd"])
        .current_dir(&dir)
        .output()
        .expect("runs");
    assert!(!out.status.success(), "elaboration must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("design unit 'gone' not found") && stderr.contains("mid.vhd:10:3)"),
        "bulk pass hid the requirement site: {}",
        stderr
    );
}

/// `deps` reports the missing unit as a W0601 warning; it carries the same
/// required-at clause as the elaboration error.
#[test]
fn deps_warning_names_the_required_at_site() {
    let mid = tmp(
        "mid4.vhd",
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity mid is\n  port ( a : in std_logic );\nend entity;\n\narchitecture rtl of mid is\nbegin\n  u_gone : entity work.gone port map ( a => a );\nend architecture;\n",
    );
    let tb = tmp(
        "tb4.vhd",
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity tb is\nend entity;\n\narchitecture sim of tb is\n  signal a : std_logic := '0';\nbegin\n  u_mid : entity work.mid port map ( a => a );\nend architecture;\n",
    );
    let out = hdlsim()
        .args([
            "deps",
            "--top",
            "tb",
            tb.to_str().unwrap(),
            mid.to_str().unwrap(),
        ])
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("design unit 'gone' not found (referenced by mid) (required at ")
            && stderr.contains("_mid4.vhd:10:3)"),
        "no required-at site in the W0601 warning: {}",
        stderr
    );
}
