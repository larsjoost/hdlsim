//! Process-global CLI options and diagnostic output settings: the run/debug
//! knobs (`--trace*`, `--max-*`, `--progress-sec`, `--no-cache`, `--cache-dir`,
//! `--dump-maps`, `--dump-consts`), the `--error-format human|json` flag,
//! the `--log-location` flag, and the single emission point for compile
//! diagnostics.
//!
//! Global (statics) on purpose: the flags are stripped from argv anywhere
//! (before or after the subcommand, like `--color`) and read from free
//! functions deep in the kernels with no state to thread them through — and
//! a debugging flag belongs on every command without each subcommand
//! re-declaring it. They are flags, not environment variables: environment
//! variables have no spell check, so a typo'd knob silently did nothing while
//! a typo'd flag is an error.

use std::path::PathBuf;

/// Run/debug/cache knobs for one invocation (see module docs).
#[derive(Default, Clone)]
pub struct RunOptions {
    pub trace_scheduler: bool,
    pub trace_dispatch: bool,
    pub trace_picked: bool,
    pub trace_calls: bool,
    pub trace_frames: bool,
    pub trace_ce: bool,
    pub trace_ce_all: bool,
    pub trace_overload: bool,
    pub trace_genrange: bool,
    pub trace_lower: bool,
    pub trace_units: bool,
    pub trace_elab: bool,
    pub max_mem_mb: Option<u64>,
    pub max_signal_mb: Option<u64>,
    pub max_proc_steps: Option<u64>,
    pub max_func_depth: Option<usize>,
    pub max_fn_calls: Option<u64>,
    pub progress_sec: Option<f64>,
    pub no_cache: bool,
    pub cache_dir: Option<PathBuf>,
    /// `--aot-check-only`: stop after the AOT capability check (AOT is on
    /// by default) — print the verdict and exit, never generating a binary
    /// or falling back to the interpreter simulation. The capability WARN
    /// (with its cause) is the deliverable.
    pub aot_check_only: bool,
    /// `--aot-census <file>`: append one JSON line per design run recording
    /// whether the AOT compiled it or fell back (with the reject reason and
    /// deepest cause). Aggregated across a corpus this yields the ranked
    /// fallback-reason distribution that prioritizes subset work. See
    /// `docs/aot-completion-plan.md` Phase 1.
    pub aot_census: Option<PathBuf>,
    /// `--aot-strict`: turn a Class A (capability-gap) AOT fallback into a
    /// hard error (exit 2) instead of a warning + interpreter fallback.
    /// Class B (X-guard) fallbacks stay warnings — they are correct for a
    /// two-state AOT. Enforces "no capability fallbacks" in CI. See
    /// `docs/aot-completion-plan.md` Phase 4.
    pub aot_strict: bool,
    /// `--aot-4state`: emit the 4-state `Sv { val, x_mask }` struct definition
    /// in the generated code. Foundation for Goal B (Phase 5) — the struct is
    /// defined but not yet used; signal storage and operations remain 2-state.
    /// See `docs/aot-completion-plan.md` Phase 5.
    pub aot_4state: bool,
    /// `--dump-maps`: wrap `hdlsim ir` output with lower-side diagnosis
    /// maps (per-module signal dims, per-entity signal maps, per-file
    /// object dims, cache provenance).
    pub dump_maps: bool,
    /// `--dump-consts`: print every constant/generic as the lowerer binds
    /// it (scope, kind, source line, width, fold status, value) — the
    /// elaboration-time view behind W0401 cascades.
    pub dump_consts: bool,
}

static RUN_OPTIONS: std::sync::OnceLock<RunOptions> = std::sync::OnceLock::new();

/// The options armed by [`apply_global_args`] (defaults until then).
pub fn run_options() -> &'static RunOptions {
    RUN_OPTIONS.get_or_init(RunOptions::default)
}

/// Diagnostic output format for the global `--error-format human|json` flag.
/// `Json` renders one JSON object per diagnostic (JSON Lines) so agents and
/// scripts can consume stderr without scraping rustc-style text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorFormat {
    Human,
    Json,
}

static ERROR_FORMAT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Arm the diagnostic output format (called from [`apply_global_args`]).
pub fn set_error_format(f: ErrorFormat) {
    ERROR_FORMAT.store(
        match f {
            ErrorFormat::Human => 0,
            ErrorFormat::Json => 1,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The armed diagnostic output format (`Human` until `--error-format` says
/// otherwise).
pub fn error_format() -> ErrorFormat {
    match ERROR_FORMAT.load(std::sync::atomic::Ordering::Relaxed) {
        1 => ErrorFormat::Json,
        _ => ErrorFormat::Human,
    }
}

static LOG_LOCATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Arm whether log lines include the source file:line of the log call
/// (called from [`apply_global_args`]).
pub fn set_log_location(on: bool) {
    LOG_LOCATION.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether log lines include the source file:line of the log call
/// (off until `--log-location` says otherwise).
pub fn log_location() -> bool {
    LOG_LOCATION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Print diagnostics to stderr in the armed [`ErrorFormat`]: rustc-style
/// human text by default, JSON Lines with `--error-format json`. This is the
/// single emission point for compile diagnostics in the CLI, so every
/// command honors the flag.
pub fn emit_diags(diags: &hdl_syntax::diagnostic::Diagnostics, db: &hdl_syntax::source::SourceDb) {
    match error_format() {
        ErrorFormat::Json => eprint!("{}", diags.render_all_json(db)),
        ErrorFormat::Human => eprint!("{}", diags.render_all(db)),
    }
}

/// Dispatch `args` (without the binary name) to a registered command.
/// Pull the global flags out of `args` and apply them:
/// - color (`--color <auto|always|never>`, `--color=<...>`, `--no-color`)
///   to the diagnostic renderer;
/// - the diagnostic format (`--error-format human|json`) via
///   [`set_error_format`];
/// - the log location flag (`--log-location`) via [`set_log_location`];
/// - the run options (`--trace*`, `--max-*`, `--progress-sec`,
///   `--no-cache`, `--cache-dir`) — armed once, before any command runs
///   (see [`RunOptions`]).
///
/// Returns the remaining args. The default color mode is always-on (NO_COLOR
/// disables); `NO_COLOR` does not override an explicit `--color always`.
/// Flags may appear before or after the subcommand and in `--flag value`
/// or `--flag=value` form; a bad value is an error (exit code 2).
pub fn apply_global_args(
    args: &[String],
) -> (Vec<String>, Option<hdl_syntax::diagnostic::ColorMode>) {
    let mut ro = RunOptions::default();
    let mut color = None;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(mode) = parse_color_flag(a, args, &mut i) {
            color = Some(mode);
        } else if a == "--error-format" || a.starts_with("--error-format=") {
            let v = flag_value(args, &mut i, a, "--error-format");
            set_error_format(match v.as_str() {
                "human" => ErrorFormat::Human,
                "json" => ErrorFormat::Json,
                _ => {
                    eprintln!(
                        "error: invalid value '{v}' for '--error-format' (expected human|json)"
                    );
                    std::process::exit(2);
                }
            });
        } else if a == "--transcript-format" || a.starts_with("--transcript-format=") {
            let v = flag_value(args, &mut i, a, "--transcript-format");
            hdl_sim::set_transcript_format(match v.as_str() {
                "human" => hdl_sim::TranscriptFormat::Human,
                "json" => hdl_sim::TranscriptFormat::Json,
                _ => {
                    eprintln!(
                        "error: invalid value '{v}' for '--transcript-format' (expected human|json)"
                    );
                    std::process::exit(2);
                }
            });
        } else if a == "--log-location" {
            set_log_location(true);
            i += 1;
        } else if !parse_run_option(a, args, &mut i, &mut ro) {
            rest.push(a.clone());
            i += 1;
        }
    }
    arm_run_options(&ro);
    (rest, color)
}

/// Parse the color flags (`--no-color`, `--color=MODE`, `--color MODE`);
/// advancing `i` past the consumed tokens. `None` when `a` is not one.
fn parse_color_flag(
    a: &str,
    args: &[String],
    i: &mut usize,
) -> Option<hdl_syntax::diagnostic::ColorMode> {
    if a == "--no-color" {
        *i += 1;
        return Some(hdl_syntax::diagnostic::ColorMode::Never);
    }
    if let Some(v) = a.strip_prefix("--color=") {
        *i += 1;
        return Some(parse_color_mode(v));
    }
    if a == "--color" {
        let v = peek_value(args, *i).unwrap_or_else(|| "auto".to_string());
        let mode = parse_color_mode(&v);
        *i += if args.get(*i + 1).is_some() && !args[*i + 1].starts_with("--") {
            2
        } else {
            1
        };
        return Some(mode);
    }
    None
}

/// Parse one run-option flag into `ro`, advancing `i` past consumed tokens.
/// `false` when `a` is not a run option (the caller keeps the arg).
fn parse_run_option(a: &str, args: &[String], i: &mut usize, ro: &mut RunOptions) -> bool {
    parse_limit_flag(a, args, i, ro)
        || parse_trace_flag(a, i, ro)
        || parse_cache_flag(a, args, i, ro)
}

/// The `--trace*` scheduler/lowering trace switches. Unknown `--trace=<what>`
/// values error like any typo.
fn parse_trace_flag(a: &str, i: &mut usize, ro: &mut RunOptions) -> bool {
    match a {
        "--trace" | "--trace=scheduler" => {
            ro.trace_scheduler = true;
            *i += 1;
        }
        s if s.starts_with("--trace=") => {
            // --trace=<what>: the scheduler trace is the only one with a
            // short name today; unknown values error like any typo.
            let val = s.strip_prefix("--trace=").unwrap_or(s);
            eprintln!("error: invalid value '{val}' for '--trace'");
            std::process::exit(2);
        }
        "--trace-dispatch" => {
            ro.trace_dispatch = true;
            *i += 1;
        }
        "--trace-picked" => {
            ro.trace_picked = true;
            *i += 1;
        }
        "--trace-calls" => {
            ro.trace_calls = true;
            *i += 1;
        }
        "--trace-frames" => {
            ro.trace_frames = true;
            *i += 1;
        }
        "--trace-ce" => {
            ro.trace_ce = true;
            *i += 1;
        }
        "--trace-ce-all" => {
            ro.trace_ce_all = true;
            *i += 1;
        }
        "--trace-overload" => {
            ro.trace_overload = true;
            *i += 1;
        }
        "--trace-lower" => {
            ro.trace_lower = true;
            *i += 1;
        }
        "--trace-genrange" => {
            ro.trace_genrange = true;
            *i += 1;
        }
        _ => return parse_pipeline_trace_flag(a, i, ro),
    }
    true
}

/// The pipeline-progress trace switches (`--trace-units`, `--trace-elab`),
/// split out to keep `parse_trace_flag` under the function-length baseline.
fn parse_pipeline_trace_flag(a: &str, i: &mut usize, ro: &mut RunOptions) -> bool {
    match a {
        "--trace-units" => {
            ro.trace_units = true;
            *i += 1;
        }
        "--trace-elab" => {
            ro.trace_elab = true;
            *i += 1;
        }
        _ => return false,
    }
    true
}

/// The cache knobs (`--no-cache`, `--cache-dir`) and the dump switches
/// (`--dump-maps`, `--dump-consts`).
fn parse_cache_flag(a: &str, args: &[String], i: &mut usize, ro: &mut RunOptions) -> bool {
    match a {
        "--no-cache" => {
            ro.no_cache = true;
            *i += 1;
        }
        "--cache-dir" => {
            let v = flag_value(args, i, a, "--cache-dir");
            ro.cache_dir = Some(PathBuf::from(v));
        }
        s if s.starts_with("--cache-dir=") => {
            let v = flag_value(args, i, a, "--cache-dir");
            ro.cache_dir = Some(PathBuf::from(v));
        }
        "--dump-maps" => {
            ro.dump_maps = true;
            *i += 1;
        }
        "--dump-consts" => {
            ro.dump_consts = true;
            *i += 1;
        }
        "--aot-check-only" => {
            ro.aot_check_only = true;
            *i += 1;
        }
        "--aot-strict" => {
            ro.aot_strict = true;
            *i += 1;
        }
        "--aot-4state" => {
            ro.aot_4state = true;
            *i += 1;
        }
        "--aot-census" => {
            let v = flag_value(args, i, a, "--aot-census");
            ro.aot_census = Some(PathBuf::from(v));
        }
        s if s.starts_with("--aot-census=") => {
            let v = flag_value(args, i, a, "--aot-census");
            ro.aot_census = Some(PathBuf::from(v));
        }
        _ => return false,
    }
    true
}

/// Parse one numeric/limit flag (`--max-mem-mb`, `--max-signal-mb`,
/// `--max-proc-steps`, `--max-func-depth`, `--max-fn-calls`,
/// `--progress-sec`) into `ro`. `false` when `a` is none of them; a
/// malformed value is a usage error (exit 2).
fn parse_limit_flag(a: &str, args: &[String], i: &mut usize, ro: &mut RunOptions) -> bool {
    if a == "--max-mem-mb" || a.starts_with("--max-mem-mb=") {
        let v = flag_value(args, i, a, "--max-mem-mb");
        ro.max_mem_mb = Some(parse_num("--max-mem-mb <MIB>", &v));
    } else if a == "--max-signal-mb" || a.starts_with("--max-signal-mb=") {
        let v = flag_value(args, i, a, "--max-signal-mb");
        ro.max_signal_mb = Some(parse_num("--max-signal-mb <MIB>", &v));
    } else if a == "--max-proc-steps" || a.starts_with("--max-proc-steps=") {
        let v = flag_value(args, i, a, "--max-proc-steps");
        ro.max_proc_steps = Some(parse_num("--max-proc-steps <N>", &v));
    } else if a == "--max-func-depth" || a.starts_with("--max-func-depth=") {
        let v = flag_value(args, i, a, "--max-func-depth");
        ro.max_func_depth = Some(parse_num("--max-func-depth <N>", &v) as usize);
    } else if a == "--max-fn-calls" || a.starts_with("--max-fn-calls=") {
        let v = flag_value(args, i, a, "--max-fn-calls");
        ro.max_fn_calls = Some(parse_num("--max-fn-calls <N>", &v));
    } else if a == "--progress-sec" || a.starts_with("--progress-sec=") {
        let v = flag_value(args, i, a, "--progress-sec");
        let s: f64 = v.parse().unwrap_or_else(|_| {
            eprintln!("error: invalid value '{v}' for '--progress-sec <S>'");
            std::process::exit(2);
        });
        ro.progress_sec = Some(s);
    } else {
        return false;
    }
    true
}

/// Extract the value of a value-taking flag in either `--flag value` or
/// `--flag=value` form, advancing `i` past the consumed tokens.
fn flag_value(args: &[String], i: &mut usize, a: &str, name: &str) -> String {
    if let Some(eq) = a.find('=') {
        *i += 1;
        a[eq + 1..].to_string()
    } else {
        match args.get(*i + 1) {
            Some(v) => {
                *i += 2;
                v.clone()
            }
            None => {
                eprintln!("error: '{name}' requires a value");
                std::process::exit(2);
            }
        }
    }
}

/// Next argv element as a flag value, when it does not look like a flag.
fn peek_value(args: &[String], i: usize) -> Option<String> {
    match args.get(i + 1) {
        Some(v) if !v.starts_with("--") => Some(v.clone()),
        _ => None,
    }
}

/// Parse a numeric flag value; a malformed value is a usage error (exit 2).
fn parse_num(flag: &str, v: &str) -> u64 {
    v.parse().unwrap_or_else(|_| {
        eprintln!("error: invalid value '{v}' for '{flag}'");
        std::process::exit(2);
    })
}

/// Arm the process-global knobs from the parsed run options: the lowerer
/// trace flags (`hdl-ir`), the compile-watchdog and simulation heartbeat
/// (`--progress-sec`), and the memory guards. The options themselves are
/// kept in [`RUN_OPTIONS`] for the pieces that are per-instance (the
/// Simulator's trace fields, the per-manager cache).
fn arm_run_options(ro: &RunOptions) {
    hdl_ir::debug::set_traces(
        ro.trace_ce,
        ro.trace_ce_all,
        ro.trace_overload,
        ro.trace_genrange,
        ro.trace_lower,
    );
    hdl_ir::debug::set_trace_units(ro.trace_units);
    hdl_ir::debug::set_trace_elab(ro.trace_elab);
    // Both flags are known by now, whichever order they appeared in.
    hdl_ir::debug::set_dump_consts(ro.dump_consts, error_format() == ErrorFormat::Json);
    let d = std::time::Duration::from_secs_f64(ro.progress_sec.unwrap_or(0.0).max(0.0));
    hdl_lib::set_progress_interval(d);
    hdl_sim::set_progress_interval(d);
    hdl_sim::meminfo::set_limits(ro.max_mem_mb, ro.max_signal_mb.unwrap_or(4096));
    let _ = RUN_OPTIONS.set(ro.clone());
}

fn parse_color_mode(v: &str) -> hdl_syntax::diagnostic::ColorMode {
    match v {
        "always" | "yes" | "1" => hdl_syntax::diagnostic::ColorMode::Always,
        "never" | "no" | "0" => hdl_syntax::diagnostic::ColorMode::Never,
        _ => hdl_syntax::diagnostic::ColorMode::Auto,
    }
}
