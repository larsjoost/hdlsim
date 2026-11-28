//! Subcommand registry — the CLI extension seam.
//!
//! Each subcommand is a module under `commands/` implementing [`Command`] and
//! registered in [`COMMANDS`]. `dispatch` looks the first argument up in the
//! registry. A command parses its args with a `clap::Parser` derive via
//! [`parse_with`], flattening in [`CommonArgs`] for the shared `-L`/`--config`/
//! `-I`/`--bundle` flags (see `commands/deps.rs` for the pattern); the parsed
//! [`CommonOpts`] are turned into a `LibraryManager` by [`build_manager`].
//! `--color`/`--no-color` are handled globally in `main.rs` because they must
//! work before the subcommand name.

mod analyze;
mod assist;
mod ast;
mod bundle;
mod check;
mod completions;
mod debug;
mod deps;
mod do_cmd;
mod doc;
mod doctor;
mod fmt;
mod gen;
mod globals;
mod help;
mod init;
mod ir;
mod lint;
pub mod lsp;
mod project;
mod prove;
mod regress;
pub mod report;
mod run;
mod transcript;
mod wave;

use self::help::{Help, HelpCmd};

// Re-exported so every existing path (`super::emit_diags` from sibling
// commands, `crate::commands::run_options`, `hdlsim::commands::apply_global_args`
// from `main`) keeps resolving after the module split.
pub use self::globals::{
    apply_global_args, emit_diags, error_format, run_options, set_error_format, ErrorFormat,
    RunOptions,
};

use anyhow::Context as _;
use hdl_lib::LibraryManager;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set when a subcommand returns an exit code the *design* chose — a
/// testbench `std.env.finish(status)` — rather than a tool failure. `main`
/// suppresses the "to report this" issue hint for it: the tb author maps
/// success/failure to exit codes however they like, and a non-zero one is
/// not a reason to file an hdlsim issue.
static DESIGN_FINISH_EXIT: AtomicBool = AtomicBool::new(false);

/// Mark the exit code about to be returned as design-requested
/// (`std.env.finish(status)`).
pub(crate) fn mark_design_finish_exit() {
    DESIGN_FINISH_EXIT.store(true, Ordering::Relaxed);
}

/// True when the last dispatch returned a design-requested exit status.
pub fn design_finish_exit() -> bool {
    DESIGN_FINISH_EXIT.load(Ordering::Relaxed)
}

/// Extension seam: implement for a new subcommand, add one entry to [`COMMANDS`].
pub trait Command {
    fn name(&self) -> &'static str;
    /// Human-readable one-liner for `hdlsim --help`.
    fn about(&self) -> &'static str;
    /// Run with the arguments after the subcommand name. Returns the exit code.
    fn run(&self, args: &[String]) -> anyhow::Result<i32>;
}

/// Library/include options shared by `run`, `check`, and future commands.
#[derive(Default)]
pub struct CommonOpts {
    pub libs: Vec<(String, PathBuf)>,
    pub config: Option<PathBuf>,
    pub incdirs: Vec<PathBuf>,
    /// `--lib-root DIR`: each subdirectory of DIR becomes a library named
    /// after the subdir.
    pub lib_roots: Vec<PathBuf>,
    /// `-S DIR`: extra on-demand project search roots (no library name).
    pub search_dirs: Vec<PathBuf>,
    /// Print indexing/resolution progress to stderr (run/debug: also sim ticks).
    pub progress: bool,
    /// `--bundle repro.tar`: extract this reproducer bundle to a temp dir and
    /// resolve the whole project (config, libraries, include dirs) from there.
    pub bundle: Option<PathBuf>,
}

/// Shared library/include/bundle flags. Commands that compile sources flatten
/// this into their args struct: `#[command(flatten)] common: CommonArgs`.
#[derive(clap::Args, Clone, Default)]
pub struct CommonArgs {
    /// Map a logical library to a directory: -L name=path.
    #[arg(long, short = 'L', value_name = "name=path")]
    pub lib: Vec<String>,
    /// Library config file (default: ./hdlsim.ini if present).
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Add an `include search directory.
    #[arg(long, short = 'I')]
    pub incdir: Vec<PathBuf>,
    /// Treat each subdirectory of DIR as a logical library named after the
    /// subdir (e.g. --lib-root $XILINX_VIVADO/data/vhdl/src maps unisim,
    /// unimacro, secureip, ...). Repeatable.
    #[arg(long, value_name = "DIR")]
    pub lib_root: Vec<PathBuf>,
    /// Add DIR to the on-demand project search roots (no library name).
    /// Repeatable.
    #[arg(long, short = 'S', value_name = "DIR")]
    pub search_dir: Vec<PathBuf>,
    /// Print library indexing / unit-resolution / simulation progress to stderr.
    #[arg(long)]
    pub progress: bool,
    /// Read the whole project from a reproducer .tar.
    #[arg(long)]
    pub bundle: Option<PathBuf>,
}

impl CommonArgs {
    /// Validate (`name=path`) and convert into [`CommonOpts`]. Takes
    /// `&self` so callers can keep reading individual flags (e.g. `run`
    /// applies the trace/limit fields to the Simulator after building the
    /// manager); the clone is a handful of small allocations, once per run.
    pub fn into_opts(&self) -> anyhow::Result<CommonOpts> {
        let mut opts = CommonOpts::default();
        for v in &self.lib {
            opts.libs.push(parse_lib_mapping(v)?);
        }
        opts.config = self.config.clone();
        opts.incdirs = self.incdir.clone();
        opts.lib_roots = self.lib_root.clone();
        opts.search_dirs = self.search_dir.clone();
        opts.progress = self.progress;
        opts.bundle = self.bundle.clone();
        Ok(opts)
    }
}

/// Parse a subcommand's args with its `clap::Parser` derive. `cmd` is the
/// subcommand name, shown in usage/help as `hdlsim <cmd>`. On `--help` or a
/// parse error the message is printed (stdout for help, stderr for errors) and
/// the exit code is returned as `Err` (0 for help, 2 for errors).
pub fn parse_with<T: clap::Parser>(cmd: &str, args: &[String]) -> Result<T, i32> {
    let argv = std::iter::once(format!("hdlsim {}", cmd)).chain(args.iter().cloned());
    match T::try_parse_from(argv) {
        Ok(v) => Ok(v),
        Err(e) => {
            let _ = e.print();
            Err(if e.use_stderr() { 2 } else { 0 })
        }
    }
}

/// Parse a `name=path` library mapping (`-L work=./rtl`).
pub fn parse_lib_mapping(v: &str) -> anyhow::Result<(String, PathBuf)> {
    let (n, p) = v
        .split_once('=')
        .ok_or_else(|| anyhow::anyhow!("-L expects name=path, got '{}'", v))?;
    if n.is_empty() || p.is_empty() {
        return Err(anyhow::anyhow!("-L expects name=path, got '{}'", v));
    }
    Ok((n.to_string(), PathBuf::from(p)))
}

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
    let mut root: Option<PathBuf> = None;
    if let Some(b) = &opts.bundle {
        let bytes =
            std::fs::read(b).with_context(|| format!("cannot read bundle {}", b.display()))?;
        let dir = std::env::temp_dir().join(format!("hdlsim_bundle_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        hdl_lib::bundle::extract_to(&bytes, &dir)
            .map_err(|e| anyhow::anyhow!("bad bundle {}: {}", b.display(), e))?;
        root = Some(dir.clone());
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
    }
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
    // Out of the box: with no config file and no -L mappings, index the
    // current directory as library `work` (recursively), so `use work.foo.all;`
    // and `entity work.foo` resolve in any project without setup.
    if root.is_none() && !config_loaded && opts.libs.is_empty() {
        mgr.add_library_dir("work", Path::new("."));
    }
    // The project root (cwd, or the bundle extraction root) is always a
    // fallback search root for units no library maps.
    mgr.add_search_root(root.clone().unwrap_or_else(|| PathBuf::from(".")));
    for (name, path) in &opts.libs {
        // With a bundle, relative -L paths resolve inside the extraction root.
        let p = match &root {
            Some(r) if !path.exists() => r.join(path),
            _ => path.clone(),
        };
        mgr.add_library_dir(name, &p);
    }
    for d in &opts.incdirs {
        let p = match &root {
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
    Ok((mgr, root))
}

/// Render an event span as `file:line` for transcript prefixes and failure
/// summaries. The line is taken at the span's *end* (last byte): Verilog
/// statement spans start right after the previous token, so the start can sit
/// on the line above the statement, while the end is on the statement's own
/// last line.
pub fn span_loc(db: &hdl_syntax::source::SourceDb, span: hdl_syntax::source::Span) -> String {
    let f = db.file(span.file);
    format!("{}:{}", f.name(), f.line_col(span.end.saturating_sub(1)).0)
}

/// Default config lookup: `./hdlsim.ini`, then each parent directory (like git
/// searching upward for `.git`), so running hdlsim from a project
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

/// Remap a CLI file argument into the bundle extraction root when it does not
/// exist on disk but does inside the bundle.
pub fn remap_into_bundle(f: &Path, root: &Option<PathBuf>) -> PathBuf {
    if let Some(r) = root {
        if !f.exists() && r.join(f).exists() {
            return r.join(f);
        }
    }
    f.to_path_buf()
}

/// Pick the top module when `--top` is omitted. VHDL architectures lower to
/// `entity/arch` variant modules while the plain entity module carries the
/// default architecture's body, so only names without `/` are candidates.
/// Exactly one candidate (or one module overall) wins; otherwise the caller
/// must pass `--top`.
pub fn pick_default_top(design: &hdl_ir::Design) -> anyhow::Result<String> {
    let mut tops: Vec<&str> = design
        .modules
        .iter()
        .map(|m| m.name.as_str())
        .filter(|n| !n.contains('/'))
        .collect();
    tops.sort_unstable();
    tops.dedup();
    let names: Vec<&str> = if tops.is_empty() {
        design.modules.iter().map(|m| m.name.as_str()).collect()
    } else {
        tops
    };
    match names.len() {
        1 => Ok(names[0].to_string()),
        _ => Err(anyhow::anyhow!(
            "multiple modules ({}); pick one with --top",
            names.join(", ")
        )),
    }
}

/// Parse a time like `100ns`, `10us`, `1ms`, `500` (bare = ns) into femtoseconds.
/// Thin anyhow-flavored wrapper over [`hdl_ir::parse_time`], which owns the
/// implementation (the simulation kernel parses `--when`/`--examine` time
/// windows too).
pub fn parse_time(s: &str) -> anyhow::Result<u64> {
    hdl_ir::parse_time(s).map_err(anyhow::Error::msg)
}

/// Parse a wall-clock duration like `30` (bare = seconds), `30s`, `1.5m`,
/// `2m` into seconds.
pub fn parse_wall_secs(s: &str) -> anyhow::Result<f64> {
    let (num, unit) = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|i| (&s[..i], &s[i..]))
        .unwrap_or((s, ""));
    let v: f64 = num
        .parse()
        .map_err(|_| anyhow::anyhow!("bad duration value '{}'", s))?;
    let mult: f64 = match unit {
        "" | "s" => 1.0,
        "m" => 60.0,
        "h" => 3600.0,
        _ => return Err(anyhow::anyhow!("unknown duration unit '{}'", unit)),
    };
    let secs = v * mult;
    if !(secs.is_finite() && secs > 0.0) {
        return Err(anyhow::anyhow!("bad duration value '{}'", s));
    }
    Ok(secs)
}

/// Repeated `-g NAME=VALUE` flags → `(name, value)` pairs; an entry without
/// `=` is a usage error.
pub fn parse_generics(args: &[String]) -> anyhow::Result<Vec<(String, String)>> {
    args.iter()
        .map(|g| {
            g.split_once('=')
                .map(|(n, v)| (n.trim().to_string(), v.trim().to_string()))
                .ok_or_else(|| anyhow::anyhow!("bad --generic '{g}' (expected NAME=VALUE)"))
        })
        .collect()
}

/// Registry of all subcommands. Add one line per new command.
pub const COMMANDS: &[&dyn Command] = &[
    &Help,
    &HelpCmd,
    &run::Run,
    &wave::Wave,
    &check::Check,
    &check::SyntaxCmd,
    &ast::Ast,
    &ir::Ir,
    &init::Init,
    &project::Project,
    &prove::Prove,
    &debug::Debug,
    &bundle::Bundle,
    &regress::Regress,
    &lsp::Lsp,
    &fmt::Fmt,
    &lint::LintCmd,
    &do_cmd::DoCmd,
    &deps::Deps,
    &assist::Assist,
    &assist::Explain,
    &gen::Gen,
    &analyze::Analyze,
    &doc::Doc,
    &doctor::Doctor,
    &completions::Completions,
];

/// Resolve the command name the user typed to a registered command: exact
/// match first, then a unique prefix (`syn` → syntax), then a single close
/// typo (`chekc` → check). Ambiguous or unknown names are an error that
/// lists the candidates — a guess never silently runs the wrong subcommand.
fn resolve_command(typed: &str) -> anyhow::Result<&'static dyn Command> {
    if let Some(c) = COMMANDS.iter().find(|c| c.name() == typed) {
        return Ok(*c);
    }
    let prefixed: Vec<&dyn Command> = COMMANDS
        .iter()
        .copied()
        .filter(|c| c.name().starts_with(typed))
        .collect();
    if prefixed.len() == 1 {
        let c = prefixed[0];
        eprintln!(
            "note: no command '{typed}' — running '{}' ({})",
            c.name(),
            c.about()
        );
        return Ok(c);
    }
    if prefixed.len() > 1 {
        let mut names: Vec<&str> = prefixed.iter().map(|c| c.name()).collect();
        names.sort_unstable();
        anyhow::bail!(
            "command '{}' is ambiguous: {}; use more characters or `hdlsim --help`",
            typed,
            names.join(", ")
        );
    }
    // No prefix: accept a single close typo as the intended command.
    let max_d = if typed.len() < 4 { 1 } else { 2 };
    let close: Vec<&dyn Command> = COMMANDS
        .iter()
        .copied()
        .filter(|c| edit_distance(c.name(), typed) <= max_d)
        .collect();
    if close.len() == 1 {
        let c = close[0];
        eprintln!(
            "note: no command '{typed}' — running closest match '{}' ({})",
            c.name(),
            c.about()
        );
        return Ok(c);
    }
    if close.len() > 1 {
        let mut names: Vec<&str> = close.iter().map(|c| c.name()).collect();
        names.sort_unstable();
        anyhow::bail!(
            "no command '{}' — closest matches: {}; see `hdlsim --help`",
            typed,
            names.join(", ")
        );
    }
    anyhow::bail!("unknown command '{}'; see `hdlsim --help`", typed)
}

/// Levenshtein distance (insert/delete/substitute), stdlib-only.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(sub);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

pub fn dispatch(args: &[String]) -> anyhow::Result<i32> {
    match args.first() {
        None => COMMANDS[0].run(&[]),
        Some(name) => {
            let cmd = resolve_command(name)?;
            cmd.run(&args[1..])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn unknown_command_is_an_error() {
        assert!(dispatch(&["frobnicate".to_string()]).is_err());
    }

    #[test]
    fn partial_command_resolves_to_unique_prefix() {
        // `wav` → wave; the routed command prints its own help, exit 0.
        assert_eq!(
            dispatch(&["wav".to_string(), "--help".to_string()]).unwrap(),
            0
        );
    }

    #[test]
    fn ambiguous_prefix_lists_candidates() {
        let err = dispatch(&["d".to_string()]).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("ambiguous"), "{msg}");
        assert!(msg.contains("deps") && msg.contains("doctor"), "{msg}");
    }

    #[test]
    fn single_typo_resolves_to_closest_command() {
        // `chekc` is edit distance 2 from `check` and from nothing else.
        assert_eq!(
            dispatch(&["chekc".to_string(), "--help".to_string()]).unwrap(),
            0
        );
    }

    #[test]
    fn clap_help_and_parse_error_exit_codes() {
        // --help prints usage and exits 0; parse errors print to stderr, exit 2.
        assert_eq!(
            dispatch(&["deps".to_string(), "--help".to_string()]).unwrap(),
            0
        );
        assert_eq!(dispatch(&["deps".to_string()]).unwrap(), 2);
        assert_eq!(
            dispatch(&["doctor".to_string(), "extra".to_string()]).unwrap(),
            2
        );
    }

    #[test]
    fn parses_times() {
        // Times are femtoseconds: 1 fs = 1, 1 ps = 1e3, 1 ns = 1e6, …
        assert_eq!(parse_time("100ns").unwrap(), 100_000_000);
        assert_eq!(parse_time("10us").unwrap(), 10_000_000_000);
        assert_eq!(parse_time("500").unwrap(), 500_000_000);
        assert_eq!(parse_time("2ms").unwrap(), 2_000_000_000_000);
        assert_eq!(parse_time("3ps").unwrap(), 3_000);
        assert!(parse_time("10xs").is_err());
    }

    #[test]
    fn common_args_parse_and_validate() {
        #[derive(Parser)]
        struct T {
            #[command(flatten)]
            common: CommonArgs,
            file: String,
        }
        let t = T::try_parse_from([
            "x",
            "-L",
            "work=./rtl",
            "--lib",
            "ieee=./ieee",
            "-I",
            "inc",
            "--bundle",
            "b.tar",
            "tb.v",
        ])
        .unwrap();
        assert_eq!(t.file, "tb.v");
        let opts = t.common.into_opts().unwrap();
        assert_eq!(opts.libs.len(), 2);
        assert_eq!(opts.libs[0].0, "work");
        assert_eq!(opts.incdirs, vec![PathBuf::from("inc")]);
        assert_eq!(opts.bundle, Some(PathBuf::from("b.tar")));
        // Bad name=path is a validation error, not a parse error.
        let t = T::try_parse_from(["x", "-L", "noequals", "tb.v"]).unwrap();
        assert!(t.common.into_opts().is_err());
        assert!(parse_lib_mapping("noequals").is_err());
    }
}
