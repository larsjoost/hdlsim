//! Unit tests for the library manager (see `lib.rs`): library-directory
//! resolution, project-root search fallback, context clauses,
//! cross-file architecture binding, built-in library wiring, and the
//! persistent parse cache.

use super::*;

#[test]
fn resolves_modules_from_library_dirs() {
    let dir = std::env::temp_dir().join(format!("hdlsim_lib_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("counter.v"),
        "module counter(input clk, output reg [7:0] q); always @(posedge clk) q <= q + 1; endmodule\n",
    )
    .unwrap();
    let mut mgr = LibraryManager::new();
    mgr.add_library_dir("work", &dir);
    let mut design = Design::default();
    // Nothing compiled yet: resolve must find + compile counter on demand.
    assert!(mgr.resolve(&mut design, "counter").unwrap());
    assert!(design.modules.iter().any(|m| m.name == "counter"));
    // Second resolve is a cache hit (no error, still true).
    assert!(mgr.resolve(&mut design, "counter").unwrap());
    // A miss reports the searched libraries.
    let err = mgr.resolve(&mut design, "nonexistent").unwrap_err();
    assert!(
        err.contains("nonexistent") && err.contains("work"),
        "{}",
        err
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_roots_resolve_units_outside_libraries_with_hint() {
    let dir = std::env::temp_dir().join(format!("hdlsim_search_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("rtl")).unwrap();
    std::fs::write(
        dir.join("rtl/my_pkg.vhd"),
        "package my_pkg is\n  constant WIDTH : natural := 8;\nend package;\n",
    )
    .unwrap();
    let mut mgr = LibraryManager::new();
    // No libraries registered; the project root is only a search root.
    mgr.add_search_root(&dir);
    let mut design = Design::default();
    // Miss: found by searching the project roots, with a W0502 hint.
    assert!(mgr.resolve(&mut design, "my_pkg").unwrap());
    assert!(design.packages.contains_key("my_pkg"));
    let warned = mgr
        .diags()
        .items
        .iter()
        .any(|d| d.code == "W0502" && d.message.contains("hdlsim init"));
    assert!(warned, "{:?}", mgr.diags().items);
    // Total miss: error names libraries, roots, and the remedy.
    let err = mgr.resolve(&mut design, "nope").unwrap_err();
    assert!(
        err.contains("nope") && err.contains("hdlsim init"),
        "{}",
        err
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn package_body_file_does_not_shadow_declaration_when_resolving() {
    let dir = std::env::temp_dir().join(format!("hdlsim_bodydecl_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The body file sorts BEFORE the declaration file: a naive first-wins
    // index would compile the body first, without the declaration in scope.
    std::fs::write(
        dir.join("a_my_pkg-body.vhd"),
        "package body my_pkg is\n  constant C : natural := WIDTH;\nend package body;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("z_my_pkg.vhd"),
        "package my_pkg is\n  constant WIDTH : natural := 8;\nend package;\n",
    )
    .unwrap();
    let mut mgr = LibraryManager::new();
    mgr.add_search_root(&dir);
    let mut design = Design::default();
    assert!(mgr.resolve(&mut design, "my_pkg").unwrap());
    let rendered = mgr.diags().render_all(mgr.db());
    assert!(
        !mgr.diags().has_errors(),
        "body compiled before decl: {}",
        rendered
    );
    // The project-search hit must name the declaration file, not the body.
    assert!(rendered.contains("z_my_pkg.vhd"), "{}", rendered);
    assert!(!rendered.contains("a_my_pkg-body.vhd"), "{}", rendered);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_declaration_applies_via_context_reference() {
    let dir = std::env::temp_dir().join(format!("hdlsim_ctxdecl_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("my_pkg.vhd"),
        "package my_pkg is\n  constant WIDTH : natural := 8;\nend package;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("my_context.vhd"),
        "context my_context is\n  use work.my_pkg.all;\nend context;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("top.vhd"),
        "context work.my_context;\nentity top is\n  port (q : out natural);\nend entity;\narchitecture rtl of top is\nbegin\n  q <= WIDTH;\nend architecture;\n",
    )
    .unwrap();
    let mut mgr = LibraryManager::new();
    mgr.add_library_dir("work", &dir);
    let mut design = Design::default();
    let paths: Vec<PathBuf> = ["my_pkg.vhd", "my_context.vhd", "top.vhd"]
        .iter()
        .map(|f| dir.join(f))
        .collect();
    mgr.compile_files(&mut design, &paths);
    let rendered = mgr.diags().render_all(mgr.db());
    assert!(!mgr.diags().has_errors(), "{}", rendered);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Write the entity file and its architecture file into `dir`; returns
/// them in that order.
fn write_entity_and_arch(dir: &Path) -> (PathBuf, PathBuf) {
    let entity = dir.join("ent.vhd");
    let arch = dir.join("arch.vhd");
    std::fs::write(
        &entity,
        "entity top is\n    port (clk : in bit; q : out bit);\nend entity;\n",
    )
    .unwrap();
    std::fs::write(
        &arch,
        "architecture rtl of top is\n    signal s : bit;\nbegin\n    q <= s;\nend architecture;\n",
    )
    .unwrap();
    (entity, arch)
}

/// Compile `paths` and assert the architecture body attached to the
/// entity module regardless of file order: no errors, the `s` signal and
/// the concurrent assign are on module `top`.
fn assert_architecture_attached(mgr: &mut LibraryManager, design: &mut Design, paths: &[PathBuf]) {
    mgr.compile_files(design, paths);
    assert!(
        !mgr.diags().has_errors(),
        "{:?}: {}",
        paths,
        mgr.diags().render_all(mgr.db())
    );
    let m = design
        .modules
        .iter()
        .find(|m| m.name == "top")
        .expect("entity lowered");
    assert!(
        m.signals.iter().any(|s| s.name == "s"),
        "architecture body attached: {:?}",
        m.signals
    );
    assert_eq!(m.assigns.len(), 1, "concurrent assign attached");
}

#[test]
fn cross_file_architecture_binds_regardless_of_order() {
    let dir = std::env::temp_dir().join(format!("hdlsim_xfile_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (entity, arch) = write_entity_and_arch(&dir);
    // Architecture file first or second: binding must be order-independent.
    for paths in [
        vec![arch.clone(), entity.clone()],
        vec![entity.clone(), arch.clone()],
    ] {
        let mut mgr = LibraryManager::new();
        let mut design = Design::default();
        assert_architecture_attached(&mut mgr, &mut design, &paths);
    }
    // A genuinely unknown entity name still errors, with a did-you-mean.
    std::fs::write(
        &arch,
        "architecture rtl of topp is\nbegin\nend architecture;\n",
    )
    .unwrap();
    let mut mgr = LibraryManager::new();
    let mut design = Design::default();
    mgr.compile_files(&mut design, &[arch.clone(), entity.clone()]);
    let rendered = mgr.diags().render_all(mgr.db());
    assert!(
        rendered.contains("architecture for unknown entity 'topp'"),
        "{}",
        rendered
    );
    assert!(rendered.contains("did you mean 'top'?"), "{}", rendered);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builtin_standard_libraries_are_wired_last() {
    let mut mgr = LibraryManager::new();
    let names = mgr.library_names();
    assert!(
        names.contains(&"std") && names.contains(&"ieee"),
        "{:?}",
        names
    );
    mgr.add_library_dir("work", Path::new("/nonexistent-work-dir"));
    // User providers come before the built-ins in search order.
    let names = mgr.library_names();
    assert_eq!(&names[..1], &["work"]);
    // The (embedded) stdlib indexes package units, and they resolve +
    // compile cleanly through the real parse+lower pipeline — no disk
    // tree needed.
    let mut design = Design::default();
    for unit in [
        "standard",
        "env",
        "std_logic_1164",
        "numeric_std",
        "std_logic_arith",
        "std_logic_signed",
        "std_logic_unsigned",
        "std_logic_textio",
    ] {
        // Packages compile but produce no module, so resolve may return
        // Ok(false); what matters is that compilation is error-free.
        assert!(mgr.resolve(&mut design, unit).is_ok(), "{}", unit);
    }
    assert!(
        !mgr.diags().has_errors(),
        "{}",
        mgr.diags().render_all(mgr.db())
    );
}

#[test]
fn parse_cache_hits_across_managers() {
    let dir = std::env::temp_dir().join(format!("hdlsim_cache_it_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("counter.v"),
        "module counter(input clk, output reg [7:0] q); always @(posedge clk) q <= q + 1; endmodule\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("tb.vhd"),
        "entity tb is end entity;\narchitecture sim of tb is\n  signal q : bit;\nbegin\n  q <= '1';\nend;\n",
    )
    .unwrap();
    let cdir = dir.join(".hdlsim-cache");

    // First manager (cold cache): parses and populates the cache.
    let mut m1 = LibraryManager::new();
    m1.enable_cache(cache::Cache::open(cdir.clone()).unwrap());
    let mut d1 = Design::default();
    m1.compile_file(&mut d1, &dir.join("counter.v")).unwrap();
    m1.compile_file(&mut d1, &dir.join("tb.vhd")).unwrap();
    assert!(d1.modules.iter().any(|m| m.name == "counter"));
    // Cold cache: the VHDL file is parsed once by the context-clause
    // pre-pass (which stores it) and its compile pass then hits the
    // cache; the Verilog file has no pre-pass and parses fresh.
    assert_eq!(m1.cache_hits(), 1);
    assert!(!m1.diags().has_errors());

    // Second manager (warm cache): same sources, parse skipped.
    let mut m2 = LibraryManager::new();
    m2.enable_cache(cache::Cache::open(cdir.clone()).unwrap());
    let mut d2 = Design::default();
    m2.compile_file(&mut d2, &dir.join("counter.v")).unwrap();
    m2.compile_file(&mut d2, &dir.join("tb.vhd")).unwrap();
    // Warm cache: counter.v's compile pass hits once; tb.vhd's
    // context-clause pre-pass and its compile pass both hit.
    assert_eq!(m2.cache_hits(), 3, "both files should hit the cache");
    assert!(d2.modules.iter().any(|m| m.name == "counter"));
    assert!(!m2.diags().has_errors());

    // Edited source → hash changes → miss, re-parse.
    std::fs::write(
        dir.join("counter.v"),
        "module counter(input clk, output reg [7:0] q); always @(posedge clk) q <= q; endmodule\n",
    )
    .unwrap();
    let mut m3 = LibraryManager::new();
    m3.enable_cache(cache::Cache::open(cdir).unwrap());
    let mut d3 = Design::default();
    m3.compile_file(&mut d3, &dir.join("counter.v")).unwrap();
    assert_eq!(m3.cache_hits(), 0, "edited file must miss the cache");
    assert!(d3.modules.iter().any(|m| m.name == "counter"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_deps_tracks_instance_and_context_clause_edges() {
    let dir = std::env::temp_dir().join(format!("hdlsim_filedeps_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("my_pkg.vhd"),
        "package my_pkg is\n  constant W : natural := 8;\nend package;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("dut.vhd"),
        "library ieee;\nuse ieee.std_logic_1164.all;\nuse work.my_pkg.all;\n\
         entity dut is port (q : out std_logic_vector(W-1 downto 0)); end entity;\n\
         architecture rtl of dut is begin q <= (others => '0'); end architecture;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("tb.vhd"),
        "entity tb is end entity;\n\
         architecture sim of tb is begin dut : entity work.dut port map (open); end architecture;\n",
    )
    .unwrap();
    let mut mgr = LibraryManager::new();
    mgr.add_library_dir("work", &dir);
    let mut design = Design::default();
    // Only the tb file is given; dut and my_pkg resolve on demand.
    mgr.compile_files(&mut design, &[dir.join("tb.vhd")]);
    hdl_ir::elab::elaborate_with(&mut design, "tb", &mut mgr).unwrap();
    let deps = mgr.file_deps(&design);
    let tb = std::fs::canonicalize(dir.join("tb.vhd")).unwrap();
    let dut = std::fs::canonicalize(dir.join("dut.vhd")).unwrap();
    let pkg = std::fs::canonicalize(dir.join("my_pkg.vhd")).unwrap();
    // tb -> dut is an instance edge; dut -> my_pkg a context-clause edge.
    assert!(deps[&tb].contains(&dut), "{:?}", deps);
    assert!(deps[&dut].contains(&pkg), "{:?}", deps);
    assert!(deps[&pkg].is_empty(), "{:?}", deps);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn progress_arms_and_disarms_the_compile_watchdog() {
    let mut mgr = LibraryManager::new();
    assert!(mgr.watch.is_none(), "fresh manager: no watchdog");
    mgr.set_progress(true);
    assert!(
        mgr.watch.is_some(),
        "--progress must arm the compile watchdog"
    );
    mgr.set_stage("elaborating design tb");
    mgr.set_stage("");
    mgr.set_progress(false);
    assert!(mgr.watch.is_none(), "disarming must stop the watchdog");
}
