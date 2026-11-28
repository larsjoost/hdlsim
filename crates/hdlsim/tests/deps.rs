//! End-to-end test for `hdlsim deps`: given only the testbench file plus a
//! `-L work=...` library mapping, the transitive dependency list must include
//! the DUT file — for both Verilog and VHDL.

use hdlsim::commands::dispatch;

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
