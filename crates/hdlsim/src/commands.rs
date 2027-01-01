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
mod aot;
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
mod manager;
mod project;
mod prove;
mod regress;
pub mod report;
mod run;
mod run_build;
mod run_par;
mod run_query;
mod transcript;
mod transcript_json;
mod wave;

use self::help::{Help, HelpCmd};

// Re-exported so every existing path (`super::emit_diags` from sibling
// commands, `crate::commands::run_options`, `hdlsim::commands::apply_global_args`
// from `main`) keeps resolving after the module split.
pub use self::globals::{
    apply_global_args, emit_diags, error_format, log_location, run_options, set_error_format,
    set_log_location, ErrorFormat, RunOptions,
};
pub use self::manager::build_manager;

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

/// Set when a subcommand stops on an internal error — a guard stop
/// (combinational loop, delta-cycle limit, recursion), a scheduler dump, or
/// an invariant violation — rather than a user-level diagnostic (compile
/// error, failed test, usage error). `main` prints the "to report this"
/// issue hint only for these: ordinary diagnostics end with their own
/// one-line summary, and the hint (which suggests uploading sources
/// publicly via `--report`) must not fire for a design bug.
static INTERNAL_ERROR_EXIT: AtomicBool = AtomicBool::new(false);

/// Mark the exit code about to be returned as an internal tool error.
pub(crate) fn mark_internal_error_exit() {
    INTERNAL_ERROR_EXIT.store(true, Ordering::Relaxed);
}

/// True when the last dispatch stopped on an internal tool error.
pub fn internal_error_exit() -> bool {
    INTERNAL_ERROR_EXIT.load(Ordering::Relaxed)
}

pub fn internal_error_report_hint() -> String {
    format!(
        "note: hdlsim {} — to report this, attach a reproducer and open an issue:\n        hdlsim bundle --out hdlsim-repro.tar --top <top> [files...]\n      https://github.com/larsjoost/hdlsim/issues/new\n        or rerun with `--report \"what went wrong\"` to file the issue automatically\n        (--report uploads the bundle with your sources publicly — see README)",
        env!("CARGO_PKG_VERSION")
    )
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
    /// Print indexing/resolution progress to stderr (run/debug: also sim ticks,
    /// and the compile/elaborate watchdog heartbeat).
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
    /// Print library indexing / unit-resolution / simulation progress to stderr,
    /// plus a compile/elaborate watchdog heartbeat (--progress-sec sets its cadence).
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

/// Render an event span as `file:line` for transcript prefixes and failure
/// summaries. The line is taken at the span's *end* (last byte): Verilog
/// statement spans start right after the previous token, so the start can sit
/// on the line above the statement, while the end is on the statement's own
/// last line.
pub fn span_loc(db: &hdl_syntax::source::SourceDb, span: hdl_syntax::source::Span) -> String {
    let f = db.file(span.file);
    format!("{}:{}", f.name(), f.line_col(span.end.saturating_sub(1)).0)
}

/// The first failure's locus for the FAILED summaries (`run`/`debug`):
/// `file:line`, plus the instance path it executed in — `file:line, scope
/// tb.uut` — so a failure inside a duplicated component is attributable. The
/// scope part is dropped when the kernel could not latch one (top-level
/// statement, concurrent assign); the whole locus is `None` when the
/// failure carries neither span nor scope.
pub fn failure_locus(
    sim: &hdl_sim::Simulator,
    db: &hdl_syntax::source::SourceDb,
) -> Option<String> {
    let loc = sim.first_failure_span().map(|sp| span_loc(db, sp));
    let scope = sim.first_failure_scope().map(|s| format!("scope {s}"));
    match (loc, scope) {
        (Some(l), Some(s)) => Some(format!("{l}, {s}")),
        (l, s) => l.or(s),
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
    if let Some(c) = resolve_prefix(typed)? {
        return Ok(c);
    }
    resolve_typo(typed)
}

/// Resolve a non-exact name by prefix. `Ok(None)` when no command starts
/// with `typed`; a unique prefix runs after a note, an ambiguous one is an
/// error listing the candidates.
fn resolve_prefix(typed: &str) -> anyhow::Result<Option<&'static dyn Command>> {
    let prefixed: Vec<&dyn Command> = COMMANDS
        .iter()
        .copied()
        .filter(|c| c.name().starts_with(typed))
        .collect();
    match prefixed.as_slice() {
        [] => Ok(None),
        [c] => {
            eprintln!(
                "note: no command '{typed}' — running '{}' ({})",
                c.name(),
                c.about()
            );
            Ok(Some(*c))
        }
        many => {
            let mut names: Vec<&str> = many.iter().map(|c| c.name()).collect();
            names.sort_unstable();
            anyhow::bail!(
                "command '{}' is ambiguous: {}; use more characters or `hdlsim --help`",
                typed,
                names.join(", ")
            )
        }
    }
}

/// No prefix hit: accept a single close typo as the intended command. The
/// distance budget grows with the typed length (1 under 4 chars, else 2).
fn resolve_typo(typed: &str) -> anyhow::Result<&'static dyn Command> {
    let max_d = if typed.len() < 4 { 1 } else { 2 };
    let close: Vec<&dyn Command> = COMMANDS
        .iter()
        .copied()
        .filter(|c| edit_distance(c.name(), typed) <= max_d)
        .collect();
    match close.as_slice() {
        [c] => {
            eprintln!(
                "note: no command '{typed}' — running closest match '{}' ({})",
                c.name(),
                c.about()
            );
            Ok(*c)
        }
        [] => anyhow::bail!("unknown command '{}'; see `hdlsim --help`", typed),
        many => {
            let mut names: Vec<&str> = many.iter().map(|c| c.name()).collect();
            names.sort_unstable();
            anyhow::bail!(
                "no command '{}' — closest matches: {}; see `hdlsim --help`",
                typed,
                names.join(", ")
            )
        }
    }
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
        // No files and no --top is a usage error: `dispatch` returns Err, which
        // main maps to exit code 2 (same as `run` with no inputs).
        assert!(dispatch(&["deps".to_string()]).is_err());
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
