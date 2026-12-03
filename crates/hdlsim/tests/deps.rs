//! End-to-end test for `hdlsim deps`: given only the testbench file plus a
//! `-L work=...` library mapping, the transitive dependency list must include
//! the DUT file — for both Verilog and VHDL.

use hdlsim::commands::dispatch;
use std::path::PathBuf;

/// One library compile (`mgr.compile_files`) of `dir/tb` plus its DUT, then
/// elaborate: the compiled-file list must contain both the DUT and the tb.
fn compiled_deps(ex: &str, dir: &str, tb: &str, dut: &str) {
    let mut mgr = hdl_lib::LibraryManager::new();
    mgr.add_library_dir("work", &std::path::PathBuf::from(format!("{}/{}", ex, dir)));
    let mut design = hdl_ir::Design::default();
    mgr.compile_files(
        &mut design,
        &[std::path::PathBuf::from(format!("{}/{}/{}", ex, dir, tb))],
    );
    hdl_ir::elab::elaborate_with(&mut design, "tb_counter", &mut mgr).unwrap();
    let files: Vec<String> = mgr
        .compiled_files()
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    assert!(files.iter().any(|f| f.ends_with(dut)), "{:?}", files);
    assert!(files.iter().any(|f| f.ends_with(tb)), "{:?}", files);
}

#[test]
fn deps_lists_transitive_files_verilog_and_vhdl() {
    // Library use never enables the parse cache (that is CLI-only, --no-cache);
    let ex = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

    // Verilog: only the tb file is given; counter.v must be resolved from -L.
    compiled_deps(ex, "counter", "tb_counter.v", "counter.v");

    // VHDL: same shape.
    compiled_deps(ex, "vhdl-counter", "tb_counter.vhd", "counter.vhd");

    // CLI: exit code 0 for a good top, 1 for an unknown top.
    let code = dispatch(&[
        "deps".to_string(),
        "--top".to_string(),
        "tb_counter".to_string(),
        "-L".to_string(),
        format!("work={}/counter", ex),
        format!("{}/counter/tb_counter.v", ex),
    ])
    .unwrap();
    assert_eq!(code, 0);
    let code = dispatch(&[
        "deps".to_string(),
        "--top".to_string(),
        "no_such_top".to_string(),
        format!("{}/counter/tb_counter.v", ex),
    ])
    .unwrap();
    assert_eq!(code, 1);
}

/// CLI: a file name only (no --top) picks the single compiled module as the
/// top, like `hdlsim run`; neither files nor --top is a usage error.
#[test]
fn deps_file_name_only_and_missing_inputs() {
    let ex = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let code = dispatch(&[
        "deps".to_string(),
        "-L".to_string(),
        format!("work={}/counter", ex),
        format!("{}/counter/tb_counter.v", ex),
    ])
    .unwrap();
    assert_eq!(code, 0);
    assert!(dispatch(&["deps".to_string()]).is_err());
}

/// CLI: `--format json` prints the top plus every compiled file mapped to
/// its direct dependencies as tagged entries (`{"file": path}` /
/// `{"builtin": {library, unit}}`), so a tree can be built.
#[test]
fn deps_json_format_lists_direct_dependencies() {
    let ex = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "deps",
            "--top",
            "tb_counter",
            "--format",
            "json",
            "--no-cache",
            "-L",
        ])
        .arg(format!("work={}/counter", ex))
        .arg(format!("{}/counter/tb_counter.v", ex))
        .output()
        .expect("hdlsim runs");
    assert!(out.status.success(), "{:?}", out.stderr);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(v["top"], "tb_counter");
    let files = v["files"].as_object().expect("files object");
    let entry = |suffix: &str| {
        files
            .iter()
            .find(|(k, _)| k.ends_with(suffix))
            .unwrap_or_else(|| panic!("no entry ending {suffix} in {files:?}"))
            .1
            .as_array()
            .expect("deps array")
    };
    // The tb's direct deps contain the DUT; the DUT has no outgoing edges.
    // ("/counter.v" — with slash — so tb_counter.v does not match.)
    assert!(
        entry("/tb_counter.v").iter().any(|d| d["file"]
            .as_str()
            .is_some_and(|f| f.ends_with("/counter.v"))),
        "{:?}",
        files
    );
    assert!(entry("/counter.v").is_empty(), "{:?}", files);
    // Dep entries are tagged objects, never raw paths: file entries carry
    // "file", and there is no string that could be mistaken for a path.
    for deps in entry("/tb_counter.v") {
        assert!(
            deps.get("file").is_some() || deps.get("builtin").is_some(),
            "untagged dep entry {deps}"
        );
    }
}

/// The missing-unit fixture: a tb that directly instantiates one entity that
/// exists (`deps_present_dut`) and one that exists nowhere
/// (`deps_missing_dut`). Direct entity instantiation — component
/// instantiations lower as bound stubs and never resolve as missing.
fn missing_unit_fixture(tag: &str) -> PathBuf {
    // The tag keeps concurrent tests (threads share the process id) apart.
    let dir =
        std::env::temp_dir().join(format!("hdlsim_deps_missing_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("deps_missing_tb.vhd"),
        "\
library ieee;
use ieee.std_logic_1164.all;

entity deps_missing_tb is
end entity deps_missing_tb;

architecture sim of deps_missing_tb is
begin
  u_dut : entity work.deps_present_dut;
  u_bad : entity work.deps_missing_dut;
end architecture sim;
",
    )
    .unwrap();
    std::fs::write(
        dir.join("deps_present_dut.vhd"),
        "\
library ieee;
use ieee.std_logic_1164.all;

entity deps_present_dut is
end entity deps_present_dut;

architecture rtl of deps_present_dut is
begin
end architecture rtl;
",
    )
    .unwrap();
    dir
}

/// Library level: the scan finds the missing unit (with the resolver's
/// searched-libraries detail) and completes the rest of the closure — the
/// present DUT compiles even though elaboration fails.
#[test]
fn deps_missing_units_scan_completes_closure() {
    let dir = missing_unit_fixture("scan");
    let mut mgr = hdl_lib::LibraryManager::new();
    mgr.add_library_dir("work", &dir);
    let mut design = hdl_ir::Design::default();
    mgr.compile_files(&mut design, &[dir.join("deps_missing_tb.vhd")]);
    assert!(hdl_ir::elab::elaborate_with(&mut design, "deps_missing_tb", &mut mgr).is_err());
    let missing = hdl_ir::elab::unresolved_instance_targets(&mut design, &mut mgr);
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].name.eq_ignore_ascii_case("deps_missing_dut"));
    assert!(missing[0].detail.is_some(), "{missing:?}");
    let files: Vec<String> = mgr
        .compiled_files()
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    assert!(
        files.iter().any(|f| f.ends_with("deps_present_dut.vhd")),
        "{files:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// CLI: exit 0, `warning[W0601]` on stderr naming the missing unit, the
/// resolvable file on stdout (text and as the JSON `missing` list).
#[test]
fn deps_missing_units_cli_warns_and_exits_zero() {
    let dir = missing_unit_fixture("cli");
    let base = |fmt: &str| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_hdlsim"));
        c.arg("--no-cache")
            .args(["deps", "--top", "deps_missing_tb", "--format", fmt, "-L"])
            .arg(format!("work={}", dir.display()))
            .arg(dir.join("deps_missing_tb.vhd"));
        c
    };
    let out = base("text").output().expect("hdlsim runs");
    assert!(out.status.success(), "{:?}", out.stderr);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("warning[W0601]"), "{err}");
    assert!(err.contains("deps_missing_dut"), "{err}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("deps_present_dut.vhd"), "{stdout}");
    assert!(!stdout.contains("deps_missing_dut.vhd"), "{stdout}");

    let out = base("json").output().expect("hdlsim runs");
    assert!(out.status.success(), "{:?}", out.stderr);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(v["missing"][0]["unit"], "deps_missing_dut");
    assert_eq!(v["missing"][0]["referenced_by"], "deps_missing_tb");
    // Builtin units are structured records, never pseudo-path strings: no
    // `<builtin ...>` appears anywhere, `builtin_units` describes the unit,
    // and the tb's deps reference it by its tagged object.
    let out_str = String::from_utf8_lossy(&out.stdout);
    assert!(!out_str.contains("<builtin"), "{out_str}");
    let builtins = v["builtin_units"].as_array().expect("builtin_units array");
    let std_logic = builtins
        .iter()
        .find(|b| b["library"] == "ieee" && b["unit"] == "std_logic_1164")
        .expect("builtin_units lists ieee:std_logic_1164");
    assert!(std_logic["deps"].is_array(), "{std_logic}");
    let files = v["files"].as_object().expect("files object");
    let tb_deps = files
        .values()
        .find(|deps| {
            deps.as_array().is_some_and(|arr| {
                arr.iter().any(|d| {
                    d.get("builtin")
                        .is_some_and(|b| b["unit"] == "std_logic_1164")
                })
            })
        })
        .and_then(|d| d.as_array())
        .expect("a file's deps reference the builtin");
    assert!(
        tb_deps.iter().any(|d| d["file"]
            .as_str()
            .is_some_and(|f| f.ends_with("deps_present_dut.vhd"))),
        "{tb_deps:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A design whose elaboration fails for a reason other than a missing unit
/// (here: an unknown top) still fails `deps` — the missing-unit tolerance
/// does not mask unrelated errors.
#[test]
fn deps_unknown_top_still_fails() {
    let ex = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["deps", "--top", "no_such_top", "-L"])
        .arg(format!("work={}/counter", ex))
        .arg(format!("{}/counter/tb_counter.v", ex))
        .output()
        .expect("hdlsim runs");
    assert_eq!(out.status.code(), Some(1), "{:?}", out.stderr);
}
