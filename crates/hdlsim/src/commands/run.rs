//! `hdlsim run` — compile (with libraries) and simulate one design.

use super::run_build;
use super::run_par;
use super::run_query::{list_processes_exit, list_signals_exit};
use super::transcript::Transcript;
use super::{parse_time, parse_with, Command, CommonArgs, CommonOpts};
use clap::Parser;
use hdl_ir::Design;
use hdl_sim::Simulator;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    about = "compile and simulate a testbench: hdlsim run --top tb [files] [--vcd w.vcd] [--max-time 10us]"
)]
pub(super) struct RunArgs {
    #[command(flatten)]
    common: CommonArgs,
    /// Top-level unit (default: the single compiled module).
    #[arg(long)]
    pub(super) top: Option<String>,
    /// Override a top-level generic: `-g NAME=VALUE` (e.g.
    /// `-g G_DATA_WIDTH=32 -g G_VERBOSE=true`). Repeatable; names are
    /// case-insensitive. The top is re-lowered with the values applied
    /// (like a generic-map variant), so widths, ranges, and generate
    /// decisions see them. Values: signed decimal integer, VHDL based
    /// literal (`16#20#`), true/false, or a single bit state ('0','1','x','z').
    #[arg(short = 'g', long = "generic", value_name = "NAME=VALUE")]
    pub(super) generic: Vec<String>,
    /// Write waves to this VCD file.
    #[arg(long)]
    vcd: Option<PathBuf>,
    /// Write waves to this .hwf file (view with `hdlsim wave`).
    #[arg(long)]
    hwf: Option<PathBuf>,
    /// Write waves to this FST file (view with `hdlsim wave`).
    #[arg(long)]
    fst: Option<PathBuf>,
    /// Write a standalone HTML wave-viewer page.
    #[arg(long)]
    wave: Option<PathBuf>,
    /// Open the live wave viewer in the browser.
    #[arg(long)]
    pub(super) live: bool,
    /// Port for --live.
    #[arg(long, default_value_t = 8085)]
    port: u16,
    /// Stop time (e.g. 10us); default: run until there are no more events.
    #[arg(long)]
    max_time: Option<String>,
    /// Wall-clock limit for the whole run (e.g. 30s, 1.5m): on expiry the
    /// run stops with a location dump and exit code 124.
    #[arg(long)]
    max_wall: Option<String>,
    /// Run the simulation on N partitions in parallel (lockstep boundary
    /// exchange between instance clusters). Default: all available cores
    /// (cgroup CPU quota aware); 1 = serial. Designs with shared RNG calls,
    /// cross-partition memories, class handles, or same-timestamp
    /// cross-partition read/write races fall back to serial automatically.
    #[arg(long)]
    pub(super) jobs: Option<usize>,
    /// Print every change of the named signals: comma-separated
    /// hierarchical names (case-insensitive; a suffix like `dut.q` matches
    /// all instances; `--list-signals` prints the exact names). Lines look
    /// like:
    /// `watch t=15ns d3 tb.dut.q 0b0001->"xxxx" driver=foo.vhd:57`.
    #[arg(long, value_name = "NAMES")]
    pub(super) watch: Option<String>,
    /// With --watch: print only transitions into x/z/metavalues, with the
    /// driving process — the fastest path to "where did the first X come
    /// from".
    #[arg(long)]
    pub(super) watch_x: bool,
    /// With --watch: also print a settled snapshot of the watched signals
    /// at every timestamp (`watch-snap` lines).
    #[arg(long)]
    pub(super) watch_deltas: bool,
    /// With --watch: cap on watch lines before suppression.
    #[arg(long, default_value_t = 2000)]
    pub(super) watch_max: u64,
    /// Echo a line when a signal changes and the rule matches:
    /// `--when 'sig=value@T0-T1'` — value and window are optional (`@T` =
    /// exactly at T, `@T0-T1` = inclusive range; value = exact bit-state
    /// match: 0x/0b literal, decimal, or — for std_logic — a single state
    /// letter). Repeatable; one signal name per spec (dot-suffix match like
    /// --watch). Lines look like:
    /// `when t=15ns d3 tb.dut.q 0b0001->"xxxx" driver=foo.vhd:57`.
    #[arg(long, value_name = "SPEC")]
    pub(super) when: Vec<String>,
    /// Print a signal's settled value once: `--examine 'sig@2us'` prints the
    /// value at exactly 2us; bare `--examine sig` prints the end-of-run
    /// value. Repeatable.
    #[arg(long, value_name = "SPEC")]
    pub(super) examine: Vec<String>,
    /// Log every evaluation of the continuous assignments driving the named
    /// signals, with the values the RHS read:
    /// `trace-assign t=15ns d3 sweep1 assign#4 ->tb.dut.y = 0b0011 (was 0b0011) reads{tb.dut.a=0b0001}`.
    /// Re-evaluations that do not change the value print too — the silence
    /// around a sensitivity bug is itself the evidence. Repeatable;
    /// dot-suffix match like --watch.
    #[arg(long, value_name = "NAMES")]
    pub(super) trace_assign: Vec<String>,
    /// List signal names (hierarchical) after elaboration and exit, no
    /// simulation — use it to find the exact name for --watch. Optional
    /// `=PATTERN` (case-insensitive substring) filters, e.g.
    /// `--list-signals=rdy`; bare `--list-signals` lists all.
    #[arg(
        long,
        value_name = "PATTERN",
        require_equals = true,
        num_args = 0..=1,
        default_missing_value = ""
    )]
    pub(super) list_signals: Option<String>,
    /// List processes (hierarchical `<scope>.p<N>` plus their source
    /// origin) after elaboration and exit, no simulation — use it to find
    /// the exact name for `--watch <name>` (a name matching no signal
    /// watches the process). Optional `=PATTERN` (case-insensitive
    /// substring) filters, e.g. `--list-processes=stripper`; bare
    /// `--list-processes` lists all.
    #[arg(
        long,
        value_name = "PATTERN",
        require_equals = true,
        num_args = 0..=1,
        default_missing_value = ""
    )]
    pub(super) list_processes: Option<String>,
    /// Save the simulator state here when the run stops (resume with --restore).
    #[arg(long)]
    pub(super) checkpoint: Option<PathBuf>,
    /// Start from a checkpoint saved by an earlier --checkpoint run.
    #[arg(long)]
    pub(super) restore: Option<PathBuf>,
    /// Collect code coverage during the run and report it at the end.
    #[arg(long)]
    pub(super) coverage: bool,
    /// Write the coverage report to this file (default: stdout).
    #[arg(long)]
    coverage_out: Option<PathBuf>,
    /// Seed for random stimulus ($random, $urandom): same seed, same sequence.
    #[arg(long)]
    pub(super) seed: Option<u64>,
    /// Prune the elaborated design before sim-init: signals nothing reads and
    /// the processes/assigns that only drive those are removed (except what
    /// --watch/--when/--examine/--trace-assign match). Results unchanged.
    #[arg(long)]
    pub(super) optimise: bool,
    /// With --optimise: print every removed signal/process/assign to stderr.
    #[arg(long)]
    pub(super) optimise_verbose: bool,
    /// Record severity failures but keep simulating past them, so one
    /// census run reports every failing assert instead of only the first.
    /// The run still exits 1 via the FAILED summary when any test failed.
    #[arg(long)]
    pub(super) no_abort_on_failure: bool,
    /// Source files.
    pub(super) files: Vec<PathBuf>,
}

pub struct Run;

impl Command for Run {
    fn name(&self) -> &'static str {
        "run"
    }
    fn about(&self) -> &'static str {
        "compile and simulate a testbench: hdlsim run --top tb [files] [--vcd w.vcd] [--max-time 10us]"
    }
    fn run(&self, args: &[String]) -> anyhow::Result<i32> {
        let a = match parse_with::<RunArgs>("run", args) {
            Ok(a) => a,
            Err(code) => return Ok(code),
        };
        let opts = a.common.into_opts()?;
        let (max_time_fs, max_wall) = time_budgets(&a)?;
        // Files may be omitted when --top is given: the top (and its
        // dependencies) are then resolved on demand from the libraries.
        if a.files.is_empty() && a.top.is_none() {
            return Err(anyhow::anyhow!(
                "no input files (or pass --top to resolve from libraries)"
            ));
        }
        let (mgr, design, flat) = match run_build::compile_and_elaborate(&opts, &a)? {
            Some(t) => t,
            None => return Ok(1),
        };
        let Some(mut sim) = run_build::build_sim(flat.clone(), a.restore.as_ref())? else {
            return Ok(1);
        };
        if let Some(code) = list_signals_exit(&sim, a.list_signals.as_ref()) {
            return Ok(code);
        }
        if let Some(code) = list_processes_exit(&sim, a.list_processes.as_ref()) {
            return Ok(code);
        }
        configure_sim(&mut sim, &opts, a.seed, a.no_abort_on_failure, mgr.db());
        let cov = if a.coverage {
            attach_coverage(&mut sim, &design)
        } else {
            None
        };
        let (live_bus, live_port) = attach_wave_sinks(&mut sim, &a)?;
        let interrupt_flag = arm_interrupt_guard(&mut sim, max_wall);
        let (mut sim, ran_parallel) = run_par::dispatch(
            sim,
            &flat,
            &a,
            &opts,
            max_time_fs,
            max_wall,
            &interrupt_flag,
        )?;
        if !ran_parallel {
            simulate_phase(&mut sim, max_time_fs);
        }
        let code = run_exit_code(&mut sim, mgr.db(), &a, cov.as_ref())?;
        if code != 0 {
            return Ok(code);
        }
        wait_for_live_viewer(&live_bus, live_port, &interrupt_flag);
        Ok(0)
    }
}

/// `--max-time` / `--max-wall` parsed to femtoseconds / seconds.
fn time_budgets(a: &RunArgs) -> anyhow::Result<(u64, Option<f64>)> {
    let max_time_fs = match &a.max_time {
        Some(v) => parse_time(v)?,
        None => u64::MAX,
    };
    let max_wall = match &a.max_wall {
        Some(v) => Some(crate::commands::parse_wall_secs(v)?),
        None => None,
    };
    Ok((max_time_fs, max_wall))
}

/// Kernel-side traces and guard overrides (`apply_global_args` armed the
/// process-global knobs; these are Simulator fields, so they follow the
/// (possibly restored) instance), the seed, `--progress` ticks, and the
/// transcript observer every run carries.
fn configure_sim(
    sim: &mut Simulator,
    opts: &CommonOpts,
    seed: Option<u64>,
    no_abort_on_failure: bool,
    db: &hdl_syntax::source::SourceDb,
) {
    let ro = crate::commands::run_options();
    // Snapshot the file table for the kernel-side watch lines (process
    // activations' statement `file:line`); see `sim/span_index.rs`. Cheap
    // (line-start offsets only), so every partition and restore gets it.
    sim.install_span_index(db);
    sim.set_trace(
        ro.trace_scheduler,
        ro.trace_dispatch,
        ro.trace_picked,
        ro.trace_calls,
    );
    sim.set_trace_frames(ro.trace_frames);
    if let Some(n) = ro.max_proc_steps {
        sim.set_max_proc_steps(n);
    }
    if let Some(n) = ro.max_func_depth {
        sim.set_max_func_depth(n);
    }
    if let Some(n) = ro.max_fn_calls {
        sim.set_max_fn_calls(n);
    }
    if let Some(s) = seed {
        sim.set_seed(s);
    }
    sim.set_no_abort_on_failure(no_abort_on_failure);
    if opts.progress {
        // `--progress` also ticks in-simulation: decile lines against
        // --max-time on stderr (see hdl_sim's progress module).
        sim.set_progress_ticks(true);
    }
    sim.add_observer(Box::new(Transcript::new(db.clone())));
}

/// The coverage collector, kept behind a shared handle so the report can be
/// written after the run.
fn attach_coverage(
    sim: &mut Simulator,
    design: &Design,
) -> Option<std::rc::Rc<std::cell::RefCell<hdl_sim::coverage::CoverageCollector>>> {
    let widths: Vec<usize> = sim.flat().signals.iter().map(|s| s.width).collect();
    let c = std::rc::Rc::new(std::cell::RefCell::new(
        hdl_sim::coverage::CoverageCollector::new(design, &widths),
    ));
    sim.add_observer(Box::new(hdl_sim::coverage::SharedCollector(c.clone())));
    Some(c)
}

/// Create a wave output file (shared by the sink blocks).
fn create_wave_file(path: &Path) -> anyhow::Result<std::fs::File> {
    std::fs::File::create(path)
        .map_err(|e| anyhow::anyhow!("cannot create {}: {}", path.display(), e))
}

/// Attach the wave sinks (`--vcd`/`--hwf`/`--fst`/`--wave`) after the
/// transcript and coverage observers. Returns the live bus and bound port
/// when `--live` was given; the post-run path closes the bus there.
fn attach_wave_sinks(
    sim: &mut Simulator,
    a: &RunArgs,
) -> anyhow::Result<(Option<hdl_wave::sinks::live::LiveBus>, Option<u16>)> {
    if let Some(path) = &a.vcd {
        let sink = hdl_wave::sinks::vcd::VcdSink::new(create_wave_file(path)?, sim.flat());
        sim.add_observer(Box::new(hdl_wave::SinkAdapter {
            sink,
            flat: sim.flat().clone(),
        }));
    }
    if let Some(path) = &a.hwf {
        let sink = hdl_wave::sinks::hwf::HwfSink::new(create_wave_file(path)?, sim.flat());
        sim.add_observer(Box::new(hdl_wave::SinkAdapter {
            sink,
            flat: sim.flat().clone(),
        }));
        println!("hdlsim: .hwf waves will be written to {}", path.display());
    }
    if let Some(path) = &a.fst {
        let sink = hdl_wave::sinks::fst::FstSink::new(create_wave_file(path)?, sim.flat());
        sim.add_observer(Box::new(hdl_wave::SinkAdapter {
            sink,
            flat: sim.flat().clone(),
        }));
        println!("hdlsim: .fst waves will be written to {}", path.display());
    }
    if let Some(path) = &a.wave {
        let sink =
            hdl_wave::sinks::html::HtmlSink::new(create_wave_file(path)?, path.clone(), sim.flat());
        sim.add_observer(Box::new(hdl_wave::SinkAdapter {
            sink,
            flat: sim.flat().clone(),
        }));
        println!("hdlsim: wave viewer will be written to {}", path.display());
    }
    if a.live {
        let (bus, bound) = attach_live_sink(sim, a.port)?;
        return Ok((Some(bus), Some(bound)));
    }
    Ok((None, None))
}

/// `--live`: serve the live wave viewer over HTTP+SSE. The server handle is
/// dropped here (it stays alive as a background task); the bus is returned
/// so the post-run path can end the SSE streams.
fn attach_live_sink(
    sim: &mut Simulator,
    port: u16,
) -> anyhow::Result<(hdl_wave::sinks::live::LiveBus, u16)> {
    let bus = hdl_wave::sinks::live::LiveBus::new(sim.flat());
    let (bound, _server) = hdl_wave::sinks::live::spawn_live_server(bus.clone(), port)
        .map_err(|e| anyhow::anyhow!("cannot start live server on port {}: {}", port, e))?;
    sim.set_stop_flag(bus.stop_flag());
    sim.add_observer(Box::new(hdl_wave::SinkAdapter {
        sink: hdl_wave::sinks::live::LiveSink::new(bus.clone()),
        flat: sim.flat().clone(),
    }));
    println!(
        "hdlsim: live waves at http://127.0.0.1:{}/ (Ctrl-C or Stop button to end)",
        bound
    );
    Ok((bus, bound))
}

/// Ctrl-C / SIGTERM: the handler only sets a flag (safe from the signal
/// context); the kernel dumps the location at a safe point. Also arms the
/// `--max-wall` budget. Returns the flag the `--live` wait polls.
fn arm_interrupt_guard(
    sim: &mut Simulator,
    max_wall: Option<f64>,
) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let interrupt_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let f = interrupt_flag.clone();
        if ctrlc::set_handler(move || f.store(true, std::sync::atomic::Ordering::Relaxed)).is_err()
        {
            eprintln!("hdlsim: note: Ctrl-C handler unavailable; interrupt dumps disabled");
        }
    }
    sim.set_interrupt_flag(interrupt_flag.clone(), 130);
    if let Some(secs) = max_wall {
        sim.set_wall_budget(std::time::Duration::from_secs_f64(secs));
    }
    interrupt_flag
}

/// The in-simulation probes: `--watch` (with x/deltas/cap) and the
/// when/examine/trace-assign rule lists.
pub(super) fn arm_probes(sim: &mut Simulator, a: &RunArgs) -> anyhow::Result<()> {
    if let Some(spec) = &a.watch {
        sim.set_watch(spec, a.watch_x, a.watch_deltas, a.watch_max)
            .map_err(anyhow::Error::msg)?;
    }
    sim.set_when_rules(&a.when).map_err(anyhow::Error::msg)?;
    sim.set_examine_rules(&a.examine)
        .map_err(anyhow::Error::msg)?;
    sim.set_trace_assigns(&a.trace_assign)
        .map_err(anyhow::Error::msg)?;
    Ok(())
}

/// The simulate phase: run to the time budget, flush the final examines, and
/// print the stopped line with the design size. A stop before the requested
/// horizon is named by its cause (the ledger) and flagged against the
/// horizon, so a truncated run cannot read as a complete one.
fn simulate_phase(sim: &mut Simulator, max_time_fs: u64) {
    let sim_phase = crate::phase::Phase::start("simulate");
    sim.run(max_time_fs);
    sim.examine_flush_final();
    sim_phase.done(format!("t={}", hdl_ir::fmt_time(sim.time())));
    let mut line = format!(
        "hdlsim: simulation stopped at t={} ({} signals, {} processes)",
        hdl_ir::fmt_time(sim.time()),
        sim.flat().signals.len(),
        sim.flat().procs.len()
    );
    match sim.stop_reason() {
        // The normal budgeted end, and an interrupt (whose `error:` line
        // and exit-code note already say why): keep the plain line.
        None | Some(hdl_sim::StopReason::HorizonReached) | Some(hdl_sim::StopReason::Interrupt) => {
        }
        Some(reason) => {
            line.push_str(&format!(" — {reason}"));
            if max_time_fs != u64::MAX {
                line.push_str(&format!(
                    "; requested horizon t={}",
                    hdl_ir::fmt_time(max_time_fs)
                ));
            }
        }
    }
    println!("{line}");
}

/// The post-run exit code: SIGINT/SIGTERM/`--max-wall` map to 130/124, a
/// failed unit test or an internal-guard stop exits 1, and
/// std.env.finish(status) becomes the process exit code. On the paths that
/// reach them, the `--checkpoint` file and the coverage report are written.
fn run_exit_code(
    sim: &mut Simulator,
    db: &hdl_syntax::source::SourceDb,
    a: &RunArgs,
    cov: Option<&std::rc::Rc<std::cell::RefCell<hdl_sim::coverage::CoverageCollector>>>,
) -> anyhow::Result<i32> {
    // Ended by SIGINT/SIGTERM or --max-wall: the dump is already in the
    // transcript; map it to the conventional exit code (130 / 124).
    if let Some((reason, rc)) = sim.interrupt_info() {
        println!("hdlsim: {reason} — exit code {rc}");
        return Ok(rc);
    }
    if let Some(code) = unreached_examines_exit(sim) {
        return Ok(code);
    }
    if let Some(p) = &a.checkpoint {
        sim.save_checkpoint(p)
            .map_err(|e| anyhow::anyhow!("cannot write checkpoint {}: {}", p.display(), e))?;
        println!("hdlsim: checkpoint written to {}", p.display());
    }
    if let Some(cov) = cov {
        report_coverage(cov, db, a.coverage_out.as_ref())?;
    }
    if let Some(code) = failures_exit(sim, db) {
        return Ok(code);
    }
    if sim.error_stopped() {
        // Stopped by an internal guard (combinational loop, delta-cycle or
        // process-step limit): the transcript already carries the `error:`
        // line — fail the run so CI does not read a truncated run as pass.
        // This is a tool defect, not a design bug: mark it so `main` prints
        // the issue-reporting hint.
        super::mark_internal_error_exit();
        return Ok(1);
    }
    if let Some(code) = finish_status_exit(sim) {
        return Ok(code);
    }
    verdict_line(sim);
    Ok(0)
}

/// Print the run's verdict line so success is greppable rather than
/// inferred from the absence of FAILED. A run bounded by `--max-time`
/// that stopped with events still pending did not finish — INCOMPLETE
/// names that instead of reading as a silent green. A run that drained
/// its event queue or ended via `$finish`/`std.env.finish` prints PASSED
/// with the assertion count.
fn verdict_line(sim: &Simulator) {
    let failures = sim.failures();
    let asserts = sim.assertions_evaluated();
    match sim.stop_reason() {
        Some(hdl_sim::StopReason::HorizonReached) => {
            let pending = if sim.has_pending_events() {
                "; events still pending"
            } else {
                ""
            };
            println!(
                "hdlsim: INCOMPLETE — {} failure(s), {} assertion(s) evaluated, \
                 but the testbench did not finish (max-time reached{})",
                failures, asserts, pending
            );
        }
        _ => {
            println!(
                "hdlsim: PASSED — {} failure(s) ({} assertion(s) evaluated)",
                failures, asserts
            );
        }
    }
}

/// `--examine` rules whose requested time was never reached: a usage error
/// (exit 2), never a silent end-of-run value substitution. Shared by `run`
/// and `debug`.
pub(super) fn unreached_examines_exit(sim: &Simulator) -> Option<i32> {
    if sim.unreached_examines().is_empty() {
        return None;
    }
    for (name, at) in sim.unreached_examines() {
        eprintln!(
            "error: --examine: t={} not reached for '{}'; run stopped at t={}",
            hdl_ir::fmt_time(*at),
            name,
            hdl_ir::fmt_time(sim.time())
        );
    }
    Some(2)
}

/// The `--coverage` report: written to `--coverage-out`, or printed.
fn report_coverage(
    cov: &std::rc::Rc<std::cell::RefCell<hdl_sim::coverage::CoverageCollector>>,
    db: &hdl_syntax::source::SourceDb,
    out: Option<&PathBuf>,
) -> anyhow::Result<()> {
    let report = cov.borrow().report(db);
    match out {
        Some(p) => {
            std::fs::write(p, &report)
                .map_err(|e| anyhow::anyhow!("cannot write {}: {}", p.display(), e))?;
            println!("hdlsim: coverage report written to {}", p.display());
        }
        None => print!("{}", report),
    }
    Ok(())
}

/// Exit 1 with the FAILED line (and the first failure's jump-to location)
/// when a unit test failed: a failed test (assert/report severity
/// **failure**, `$fatal`, SVA assertions) makes the whole run fail so CI
/// and scripts catch it. Severity error prints but never fails the run.
fn failures_exit(sim: &Simulator, db: &hdl_syntax::source::SourceDb) -> Option<i32> {
    (sim.failures() > 0).then(|| {
        let mut msg = format!("hdlsim: FAILED — {} test failure(s)", sim.failures());
        // First failure gets a jump-to location (and the instance path it
        // executed in) when the kernel latched the failing statement's
        // span/scope.
        if let Some(locus) = super::failure_locus(sim, db) {
            msg = format!("{} (first at {})", msg, locus);
        }
        println!(
            "{}",
            hdl_syntax::diagnostic::paint(hdl_syntax::diagnostic::color_enabled(), "1;31", &msg)
        );
        1
    })
}

/// std.env.finish(status): the STATUS argument becomes the process exit code
/// (OS exit codes are 0..=255). The tb chose this exit code — main must not
/// print the issue-reporting hint for it: hdlsim's own exit-code contract
/// reserves 2 for usage errors, and a tb-chosen status is not an hdlsim
/// failure.
fn finish_status_exit(sim: &Simulator) -> Option<i32> {
    let status = sim.finish_status()?;
    println!(
        "hdlsim: testbench std.env.finish({status}) — exit code {}",
        status & 0xFF
    );
    super::mark_design_finish_exit();
    Some(status & 0xFF)
}

/// `--live`: end the SSE streams (they drain their backlog first), but keep
/// the HTTP server up so the finished waves stay in the browser until
/// Ctrl-C. The Ctrl-C handler is flag-based, so watch the flag here (short
/// sleep slices) instead of relying on the default signal death to end the
/// server.
fn wait_for_live_viewer(
    bus: &Option<hdl_wave::sinks::live::LiveBus>,
    port: Option<u16>,
    interrupt_flag: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    let Some(bus) = bus else { return };
    bus.close();
    let Some(port) = port else { return };
    println!(
        "hdlsim: waves still viewable at http://127.0.0.1:{}/ — press Ctrl-C to exit",
        port
    );
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if interrupt_flag.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
    }
}
