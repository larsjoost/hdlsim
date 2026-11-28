//! Library-manager construction from the common CLI options — the seam
//! every compile-based subcommand goes through (`build_manager`).

use super::{run_options, CommonOpts};
use anyhow::Context as _;
use hdl_lib::LibraryManager;
use std::path::{Path, PathBuf};

/// Build a `LibraryManager` from common options: config file (explicit
/// `--config`, else `./hdlsim.ini` if it exists), then `-L` mappings, then `-I`.
///
/// With `--bundle FILE` the bundle is extracted to a fresh temp dir first and
/// everything (config, libraries, include dirs) resolves from there; the
/// returned `Option<PathBuf>` is that extraction root (so callers can remap
/// file arguments into it), `None` otherwise.
pub fn build_manager(opts: &CommonOpts) -> anyhow::Result<(LibraryManager, Option<PathBuf>)> {
    let mut mgr = LibraryManager::new();
    let ro = run_options();
    mgr.use_cache_options(ro.no_cache, ro.cache_dir.clone());
    mgr.set_progress(opts.progress);
    let root = match &opts.bundle {
        Some(b) => Some(extract_bundle(&mut mgr, b)?),
        None => None,
    };
    load_config(&mut mgr, opts, root.as_ref())?;
    map_library_dirs(&mut mgr, opts, root.as_ref());
    Ok((mgr, root))
}

/// With `--bundle FILE`: extract the .tar to a fresh per-process temp dir and
/// resolve the config, libraries, and include dirs from it. Returns the
/// extraction root (callers remap file arguments into it).
fn extract_bundle(mgr: &mut LibraryManager, b: &Path) -> anyhow::Result<PathBuf> {
    let bytes = std::fs::read(b).with_context(|| format!("cannot read bundle {}", b.display()))?;
    let dir = std::env::temp_dir().join(format!("hdlsim_bundle_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    hdl_lib::bundle::extract_to(&bytes, &dir)
        .map_err(|e| anyhow::anyhow!("bad bundle {}: {}", b.display(), e))?;
    let cfg = dir.join("hdlsim.ini");
    if cfg.is_file() {
        mgr.load_config(&cfg).map_err(anyhow::Error::msg)?;
    }
    // Bundles record include dirs as inc/0, inc/1, ...
    let inc = dir.join("inc");
    if inc.is_dir() {
        let mut subs: Vec<PathBuf> = std::fs::read_dir(&inc)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        subs.sort();
        for s in subs {
            if s.is_dir() {
                mgr.add_incdir(s);
            }
        }
    }
    Ok(dir)
}

/// Load the library config (`--config`, else `./hdlsim.ini` found upwards)
/// unless a bundle already provided one. With no config and no `-L` flags,
/// index the current directory as library `work` (recursively), so
/// `use work.foo.all;` and `entity work.foo` resolve in any project without
/// setup.
fn load_config(
    mgr: &mut LibraryManager,
    opts: &CommonOpts,
    root: Option<&PathBuf>,
) -> anyhow::Result<()> {
    let config = match &opts.config {
        Some(c) => Some(c.clone()),
        None => find_config_upwards(Path::new(".")),
    };
    let mut config_loaded = false;
    if root.is_none() {
        if let Some(c) = &config {
            mgr.load_config(c).map_err(anyhow::Error::msg)?;
            config_loaded = true;
        }
    }
    if root.is_none() && !config_loaded && opts.libs.is_empty() {
        mgr.add_library_dir("work", Path::new("."));
    }
    Ok(())
}

/// Search roots and library/include mappings: the project root (cwd, or the
/// bundle extraction root) is always a fallback search root for units no
/// library maps; then `-L`, `-I` (bundle-relative when the path does not
/// exist on disk), `--lib-root` + Xilinx env auto-detection, and `-S`.
fn map_library_dirs(mgr: &mut LibraryManager, opts: &CommonOpts, root: Option<&PathBuf>) {
    mgr.add_search_root(root.cloned().unwrap_or_else(|| PathBuf::from(".")));
    for (name, path) in &opts.libs {
        // With a bundle, relative -L paths resolve inside the extraction root.
        let p = match root {
            Some(r) if !path.exists() => r.join(path),
            _ => path.clone(),
        };
        mgr.add_library_dir(name, &p);
    }
    for d in &opts.incdirs {
        let p = match root {
            Some(r) if !d.exists() => r.join(d),
            _ => d.clone(),
        };
        mgr.add_incdir(p);
    }
    // Library roots (--lib-root and Xilinx env auto-detection): each subdir
    // with sources becomes a library named after the subdir. Explicit ini/-L
    // mappings come first, so they win on unit-name collisions.
    for lr in &opts.lib_roots {
        mgr.add_lib_root(lr);
    }
    for xr in hdl_lib::providers::xilinx_lib_roots_from_env() {
        mgr.add_lib_root(&xr);
    }
    for d in &opts.search_dirs {
        mgr.add_search_root(d.clone());
    }
}

/// Default config lookup: `./hdlsim.ini`, then each parent directory (like
/// git searching upward for `.git`), so running hdlsim from a project
/// subdirectory still picks up the project root's `hdlsim.ini`. Relative
/// paths inside the ini resolve against the ini's own directory.
fn find_config_upwards(start: &Path) -> Option<PathBuf> {
    let mut dir = start.canonicalize().ok()?;
    loop {
        let cand = dir.join("hdlsim.ini");
        if cand.is_file() {
            return Some(cand);
        }
        if !dir.pop() {
            return None;
        }
    }
}
