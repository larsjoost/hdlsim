//! `hdlsim init` — scan the current project and write an `hdlsim.ini` library
//! config, so design units resolve instantly (indexed) instead of via the
//! on-demand project search.

use super::{parse_with, Command};
use clap::Parser;
use hdl_lib::providers::library_name_from_dir;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One library name maps to exactly one directory: when several dirs share a
/// name (e.g. the source dir and a deep build-tree copy under `vivado/...`),
/// keep the shallowest path; ties keep the first in sorted walk order.
fn prefer_dir(current: &Path, candidate: &Path) -> bool {
    candidate.components().count() < current.components().count()
}

#[derive(Parser)]
#[command(
    about = "set up this project: scan the sources, write hdlsim.ini",
    long_about = "Scan the project tree and write ./hdlsim.ini with a [Library] section.\n\
\n\
Each directory containing VHDL sources maps to a logical library named after\n\
the directory's last path component (one line per name; if several dirs share\n\
a name, the shallowest path wins, so build-tree copies under vivado/... lose\n\
to the real source dir). The project root itself is `work = .`, which indexes\n\
the whole tree recursively. `library X;` clauses in the sources are NOT used\n\
for naming \u{2014} they are often stale copy-paste.\n\
\n\
Vendor library roots (--lib-root, or $HDLSIM_XILINX_LIBS / $XILINX_VIVADO and\n\
$XILINX_HLS `data/vhdl/src`) are persisted as absolute `name = path` lines, so\n\
e.g. Xilinx unisim/unimacro/secureip resolve without manual -L flags. Xilinx\n\
XPM macros are SystemVerilog-only and sit one level down, under\n\
`data/ip/xpm/<family>/hdl` (xpm_cdc, xpm_fifo, xpm_memory) - pass\n\
`--lib-root $XILINX_VIVADO/data/ip/xpm` to map each family as well. XPM's\n\
interface-typed ports also need the bus definitions:\n\
`busdef = $XILINX_VIVADO/data/rsb/busdef` (vivado_interfaces.svh).\n\
`data/vhdl/src/synopsys` holds several LRM eras side by side\n\
(`compileToIeee` 93-era, `compileToIeee_2008`, `compileToIeee_2019`); map\n\
only the era the design uses - the whole tree pulls in units referencing\n\
types the built-in ieee does not declare (e.g. std_logic_vector_93).\n\
`--lib-dir NAME=DIR` (or bare DIR) maps exactly one directory as a library\n\
named NAME (or the dir's last component); explicit entries override the\n\
same name from the scan or a --lib-root, so exact-granularity vendor dirs\n\
map in one command.\n\
\n\
Examples:\n  \
  hdlsim init                          # write ./hdlsim.ini\n  \
  hdlsim init --progress               # show scan progress on stderr\n  \
  hdlsim init --root ~/proj --force    # scan another tree, overwrite\n  \
  hdlsim init --lib-root $XILINX_VIVADO/data/vhdl/src --lib-root $XILINX_VIVADO/data/ip/xpm\n  \
  hdlsim init --lib-root $XILINX_VIVADO/data/ip/xpm \\\n  \
              --lib-dir busdef=$XILINX_VIVADO/data/rsb/busdef \\\n  \
              --lib-dir synopsys=$XILINX_VIVADO/data/vhdl/src/synopsys/compileToIeee"
)]
struct InitArgs {
    /// Overwrite an existing hdlsim.ini.
    #[arg(long)]
    force: bool,
    /// Project root to scan (default: current directory).
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Print scan progress to stderr.
    #[arg(long)]
    progress: bool,
    /// Persist each subdirectory of DIR as a library named after the subdir
    /// (e.g. --lib-root $XILINX_VIVADO/data/vhdl/src maps unisim, unimacro, ...).
    /// Repeatable. Env fallback: HDLSIM_XILINX_LIBS, XILINX_VIVADO, XILINX_HLS.
    #[arg(long, value_name = "DIR")]
    lib_root: Vec<PathBuf>,
    /// Persist DIR itself as exactly one library, named after its last path
    /// component or explicitly with NAME=DIR (e.g. --lib-dir
    /// synopsys=$XILINX_VIVADO/data/vhdl/src/synopsys/compileToIeee). Use it
    /// for vendor trees that need exact granularity — a --lib-root would map
    /// the surrounding tree and mix LRM eras. Repeatable; repeating a name
    /// keeps the last one, and an explicit entry overrides the same name
    /// derived from the scan or a --lib-root.
    #[arg(long, value_name = "NAME=DIR")]
    lib_dir: Vec<String>,
}

pub struct Init;

impl Command for Init {
    fn name(&self) -> &'static str {
        "init"
    }
    fn about(&self) -> &'static str {
        "set up this project: scan the sources, write hdlsim.ini"
    }
    fn run(&self, args: &[String]) -> anyhow::Result<i32> {
        let a = match parse_with::<InitArgs>("init", args) {
            Ok(a) => a,
            Err(code) => return Ok(code),
        };
        let root = a.root.canonicalize().unwrap_or_else(|_| a.root.clone());
        let path = Path::new("hdlsim.ini");
        if path.exists() && !a.force {
            return Err(anyhow::anyhow!(
                "hdlsim.ini already exists (use --force to overwrite)"
            ));
        }
        let mut scan = scan_sources(&root, a.progress);
        // Vendor library roots (--lib-root, plus Xilinx env auto-detection):
        // persist each subdir with sources as an absolute `name = path` line.
        // Project-local mappings win on name collisions.
        let mut lib_roots = a.lib_root.clone();
        lib_roots.extend(hdl_lib::providers::xilinx_lib_roots_from_env());
        persist_lib_roots(&mut scan.lib_dirs, &lib_roots);
        persist_lib_dirs(&mut scan.lib_dirs, &a.lib_dir).map_err(|e| anyhow::anyhow!("{e}"))?;
        let ini = render_ini(&scan.lib_dirs);
        std::fs::write(path, &ini)
            .map_err(|e| anyhow::anyhow!("cannot write hdlsim.ini: {}", e))?;
        print_summary(&scan, &root);
        Ok(0)
    }
}

/// What the init scan found: per-directory library mappings, file-type
/// counts and the total for the summary line.
struct Scan {
    lib_dirs: BTreeMap<String, PathBuf>,
    n_vhdl: usize,
    n_verilog: usize,
    n_files: usize,
}

/// Scan the project for source files (paths only — no parsing and no file
/// reads, so the scan itself is fast) and derive each directory's logical
/// library from its last path component (`library X;` clauses in the files
/// are often stale copy-paste and not reliable). The project root itself is
/// covered by `work = .`, so it maps no library.
fn scan_sources(root: &Path, progress: bool) -> Scan {
    let files = if progress {
        hdl_lib::providers::walk_source_files_with(root, |dir, n| {
            eprint!("\r  scanning {} ({} files)   ", dir.display(), n);
        })
    } else {
        hdl_lib::providers::walk_source_files(root)
    };
    if progress {
        eprintln!();
    }
    let mut scan = Scan {
        lib_dirs: BTreeMap::new(),
        n_vhdl: 0,
        n_verilog: 0,
        n_files: files.len(),
    };
    for file in &files {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("vhd") | Some("vhdl") => scan.n_vhdl += 1,
            Some(_) => scan.n_verilog += 1,
            None => {}
        }
        if !matches!(ext.as_deref(), Some("vhd") | Some("vhdl")) {
            continue;
        }
        let dir = file
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        if dir.as_os_str().is_empty() || dir == Path::new(".") {
            continue; // project root is covered by `work = .`
        }
        if let Some(name) = library_name_from_dir(&dir) {
            match scan.lib_dirs.get(&name) {
                Some(cur) if !prefer_dir(cur, &dir) => {}
                _ => {
                    scan.lib_dirs.insert(name, dir);
                }
            }
        }
    }
    scan
}

/// Persist each vendor-root subdir with sources as a library; existing
/// (project-local) mappings with the same name stay.
fn persist_lib_roots(lib_dirs: &mut BTreeMap<String, PathBuf>, lib_roots: &[PathBuf]) {
    for lr in lib_roots {
        let lr = lr.canonicalize().unwrap_or_else(|_| lr.clone());
        for (name, dir) in hdl_lib::providers::lib_root_libraries(&lr) {
            lib_dirs.entry(name).or_insert(dir);
        }
    }
}

/// One `--lib-dir` value: `NAME=DIR` names the library explicitly, a bare
/// `DIR` names it after the path's last component.
fn parse_lib_dir(value: &str) -> (Option<String>, &str) {
    match value.split_once('=') {
        Some((name, path)) if !name.is_empty() && !path.is_empty() => {
            (Some(name.to_string()), path)
        }
        _ => (None, value),
    }
}

/// Persist explicit `--lib-dir` entries: DIR itself as exactly one library,
/// overriding any mapping derived for the same name (the user asked for
/// this exact directory — e.g. the Synopsys 93-era tree, where a broader
/// mapping would mix LRM eras).
fn persist_lib_dirs(
    lib_dirs: &mut BTreeMap<String, PathBuf>,
    entries: &[String],
) -> Result<(), String> {
    for e in entries {
        let (explicit, raw) = parse_lib_dir(e);
        let dir = PathBuf::from(raw)
            .canonicalize()
            .map_err(|err| format!("cannot resolve --lib-dir {raw}: {err}"))?;
        let raw_name = explicit.unwrap_or_else(|| {
            dir.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let Some(name) = hdl_lib::providers::sanitize_library_name(&raw_name) else {
            return Err(format!(
                "--lib-dir {raw}: '{raw_name}' does not name a library (empty or reserved)"
            ));
        };
        lib_dirs.insert(name, dir);
    }
    Ok(())
}

/// The ini text: `work = .` indexes the whole tree recursively; the
/// per-library lines additionally map each logical library name to one
/// source directory (named after the directory).
fn render_ini(lib_dirs: &BTreeMap<String, PathBuf>) -> String {
    let mut ini = String::from(
        "# hdlsim library configuration (generated by `hdlsim init`)\n[Library]\nwork = .\n",
    );
    for (lib, d) in lib_dirs {
        let rel = if d.as_os_str().is_empty() || d == Path::new(".") {
            ".".to_string()
        } else {
            d.display().to_string()
        };
        ini.push_str(&format!("{lib} = {rel}\n"));
    }
    ini
}

/// The post-write summary: file counts, the sorted library list (or the
/// note that `work = .` covers everything), and the indexing hint.
fn print_summary(scan: &Scan, root: &Path) {
    println!(
        "created hdlsim.ini — {} source files ({} VHDL, {} Verilog) under {}, {} logical librar{}",
        scan.n_files,
        scan.n_vhdl,
        scan.n_verilog,
        root.display(),
        scan.lib_dirs.len(),
        if scan.lib_dirs.len() == 1 { "y" } else { "ies" }
    );
    if scan.lib_dirs.is_empty() {
        println!("no VHDL sub-directories found; `work = .` covers the whole tree");
    } else {
        println!("libraries: {}", {
            let mut v: Vec<&String> = scan.lib_dirs.keys().collect();
            v.sort();
            v.into_iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        });
    }
    println!("resolution is now indexed — no on-demand search needed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_name_from_dir_uses_last_component() {
        assert_eq!(
            library_name_from_dir(Path::new("hw/hdl/sccore/processor")),
            Some("processor".to_string())
        );
        assert_eq!(
            library_name_from_dir(Path::new("hw/Hdl/SCInt")),
            Some("scint".to_string())
        );
        assert_eq!(
            library_name_from_dir(Path::new("hw/2nd-gen")),
            Some("lib_2nd_gen".to_string())
        );
        assert_eq!(library_name_from_dir(Path::new(".")), None);
        assert_eq!(library_name_from_dir(Path::new("ieee")), None);
        assert_eq!(library_name_from_dir(Path::new("work")), None);
    }
}

#[cfg(test)]
mod dedupe_tests {
    use super::*;

    #[test]
    fn prefer_dir_keeps_shallowest() {
        let src = Path::new("hw/hdl/sccore/acmb_azimuth_combiner");
        let copy = Path::new(
            "vivado/pcm/rtl/project.srcs/sources_1/imports/hw/hdl/sccore/acmb_azimuth_combiner",
        );
        assert!(!prefer_dir(src, copy));
        assert!(prefer_dir(copy, src));
        // Equal depth: keep the current one (first in sorted walk order).
        assert!(!prefer_dir(Path::new("a/x"), Path::new("b/x")));
    }
}

#[cfg(test)]
mod lib_dir_tests {
    use super::*;

    #[test]
    fn parse_lib_dir_accepts_name_and_bare_path() {
        assert_eq!(
            parse_lib_dir("busdef=/x/rsb/busdef"),
            (Some("busdef".to_string()), "/x/rsb/busdef")
        );
        assert_eq!(parse_lib_dir("/x/rsb/busdef"), (None, "/x/rsb/busdef"));
        // A lone '=' or empty halves is not an explicit name.
        assert_eq!(parse_lib_dir("=busdef"), (None, "=busdef"));
        assert_eq!(parse_lib_dir("busdef="), (None, "busdef="));
    }

    #[test]
    fn persist_lib_dirs_names_overrides_and_rejects() {
        let base = std::env::temp_dir().join(format!("hdlsim-libdir-{}", std::process::id()));
        let busdef = base.join("rsb/busdef");
        let synopsys = base.join("vhdl/src/synopsys/compileToIeee");
        let ieee = base.join("vhdl/src/ieee");
        for d in [&busdef, &synopsys, &ieee] {
            std::fs::create_dir_all(d).unwrap();
        }
        let mut lib_dirs = BTreeMap::new();

        // A bare path names the library after the last component.
        persist_lib_dirs(&mut lib_dirs, &[format!("busdef={}", busdef.display())]).unwrap();
        assert_eq!(
            lib_dirs.get("busdef"),
            Some(&busdef.canonicalize().unwrap())
        );

        // NAME=DIR maps under the explicit name, overriding a derived one.
        persist_lib_dirs(&mut lib_dirs, &[format!("synopsys={}", synopsys.display())]).unwrap();
        assert_eq!(
            lib_dirs.get("synopsys"),
            Some(&synopsys.canonicalize().unwrap())
        );

        // Repeating a name keeps the last entry.
        persist_lib_dirs(&mut lib_dirs, &[format!("busdef={}", ieee.display())]).unwrap();
        assert_eq!(lib_dirs.get("busdef"), Some(&ieee.canonicalize().unwrap()));

        // Reserved names and missing dirs fail loudly.
        let err =
            persist_lib_dirs(&mut lib_dirs, &[format!("ieee={}", busdef.display())]).unwrap_err();
        assert!(err.contains("does not name a library"), "{err}");
        let err =
            persist_lib_dirs(&mut lib_dirs, &["busdef=/no/such/dir".to_string()]).unwrap_err();
        assert!(err.contains("cannot resolve"), "{err}");

        std::fs::remove_dir_all(&base).unwrap();
    }
}
