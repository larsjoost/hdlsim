//! Parallel-dispatch helpers for `hdlsim run` (see `run.rs`): the `--jobs`
//! default (all cores, cgroup-quota aware) and the lockstep parallel driver
//! wiring with automatic serial fallback.

use super::run::{arm_probes, RunArgs};
use crate::commands::CommonOpts;
use hdl_ir::elab;
use hdl_sim::Simulator;

pub(super) fn effective_jobs(a: &RunArgs) -> usize {
    if let Some(j) = a.jobs {
        return j.max(1);
    }
    default_cores()
}

/// Cores this process may actually use: scheduler affinity capped by the
/// cgroup CPU quota (containers often expose N CPUs of affinity but a lower
/// bandwidth quota; oversubscribed spinning threads then only slow the run
/// down).
fn default_cores() -> usize {
    let affinity = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    affinity.min(cgroup_quota_cores().unwrap_or(usize::MAX))
}

/// The cgroup CPU bandwidth quota in whole cores, if set (Linux).
#[cfg(target_os = "linux")]
fn cgroup_quota_cores() -> Option<usize> {
    // cgroup v2: "<quota> <period>" in microseconds, "max" = unlimited.
    if let Ok(s) = std::fs::read_to_string("/sys/fs/cgroup/cpu.max") {
        let mut it = s.split_whitespace();
        if let (Some(q), Some(p)) = (it.next(), it.next()) {
            if q != "max" {
                if let (Ok(q), Ok(p)) = (q.parse::<u64>(), p.parse::<u64>()) {
                    if p > 0 {
                        return Some(q.div_ceil(p) as usize);
                    }
                }
            }
        }
    }
    // cgroup v1.
    let read = |p: &str| std::fs::read_to_string(p).ok()?.trim().parse::<u64>().ok();
    if let (Some(q), Some(p)) = (
        read("/sys/fs/cgroup/cpu/cpu.cfs_quota_us"),
        read("/sys/fs/cgroup/cpu/cpu.cfs_period_us"),
    ) {
        if q > 0 && p > 0 {
            return Some(q.div_ceil(p) as usize);
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn cgroup_quota_cores() -> Option<usize> {
    None
}

/// Try the lockstep parallel driver; returns the simulator to use afterwards
/// and whether the parallel run already executed. On `Err` (design not
/// safely partitionable) the observers are restored and the template runs
/// the ordinary serial path.
/// Per-run environment shared by the serial and parallel paths.
pub(super) struct RunEnv<'a> {
    opts: &'a CommonOpts,
    a: &'a RunArgs,
    max_wall: Option<f64>,
    interrupt_flag: &'a std::sync::Arc<std::sync::atomic::AtomicBool>,
}

pub(super) fn run_parallel_or_serial(
    mut sim: Simulator,
    flat: &elab::Flat,
    jobs: usize,
    max_time_fs: u64,
    env: &RunEnv,
) -> (Simulator, bool) {
    let observers = sim.take_observers();
    let flat = flat.clone();
    let setup = |s: &mut Simulator, idx: usize| {
        configure_partition(
            s,
            env.opts,
            env.a.seed,
            env.interrupt_flag,
            env.max_wall,
            env.a,
            idx,
        );
    };
    let sim_phase = crate::phase::Phase::start("simulate");
    match hdl_sim::sim::par::run_parallel(&flat, jobs, max_time_fs, observers, &setup) {
        Ok(primary) => {
            sim_phase.done(format!("t={}", hdl_ir::fmt_time(primary.time())));
            print_parallel_stop(&primary, max_time_fs);
            (primary, true)
        }
        Err(observers) => {
            // Serial fallback: the template's probe arming was silent, so
            // re-arm with reports to keep the output identical to `--jobs 1`.
            sim.set_observers(observers);
            sim.set_probe_silent(false);
            let _ = arm_probes(&mut sim, env.a);
            (sim, false)
        }
    }
}

/// Per-partition simulator configuration: the scalar knobs from
/// `configure_sim` (no observers — those live on the driver) plus the
/// interrupt/wall guards and the probes (ownership-gated in the kernel).
fn configure_partition(
    sim: &mut Simulator,
    opts: &CommonOpts,
    seed: Option<u64>,
    interrupt_flag: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    max_wall: Option<f64>,
    a: &RunArgs,
    idx: usize,
) {
    let ro = crate::commands::run_options();
    sim.set_trace(
        idx == 0 && ro.trace_scheduler,
        idx == 0 && ro.trace_dispatch,
        idx == 0 && ro.trace_picked,
        idx == 0 && ro.trace_calls,
    );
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
    sim.set_no_abort_on_failure(a.no_abort_on_failure);
    if opts.progress && idx == 0 {
        sim.set_progress_ticks(true);
    }
    sim.set_interrupt_flag(interrupt_flag.clone(), 130);
    if let Some(secs) = max_wall {
        sim.set_wall_budget(std::time::Duration::from_secs_f64(secs));
    }
    if idx > 0 {
        sim.set_probe_silent(true);
    }
    let _ = arm_probes(sim, a);
}

/// Dispatch to the lockstep parallel driver when the run is parallel-safe
/// (`--jobs` > 1, no `--restore`/`--checkpoint`/`--live`), else return the
/// template simulator for the ordinary serial path. Probe reports are
/// silenced on the template for the parallel attempt so partition 0's
/// arming is the only one that prints.
pub(super) fn dispatch(
    mut sim: Simulator,
    flat: &elab::Flat,
    a: &RunArgs,
    opts: &CommonOpts,
    max_time_fs: u64,
    max_wall: Option<f64>,
    interrupt_flag: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<(Simulator, bool)> {
    let jobs = effective_jobs(a);
    let want_parallel = jobs > 1 && a.restore.is_none() && a.checkpoint.is_none() && !a.live;
    sim.set_probe_silent(want_parallel);
    arm_probes(&mut sim, a)?;
    if !want_parallel {
        return Ok((sim, false));
    }
    let env = RunEnv {
        opts,
        a,
        max_wall,
        interrupt_flag,
    };
    Ok(run_parallel_or_serial(sim, flat, jobs, max_time_fs, &env))
}

/// Print the post-run stop line for the parallel path: JSON stop event with
/// `--transcript-format json`, else the human line with the cause ledger.
fn print_parallel_stop(primary: &Simulator, max_time_fs: u64) {
    if hdl_sim::transcript_json() {
        println!(
            "{}",
            super::transcript_json::stop_event(primary, Some(primary.parallel_partitions()))
        );
        return;
    }
    let mut line = format!(
        "hdlsim: simulation stopped at t={} ({} signals, {} processes, {} partitions)",
        hdl_ir::fmt_time(primary.time()),
        primary.flat().signals.len(),
        primary.flat().procs.len(),
        primary.parallel_partitions(),
    );
    match primary.stop_reason() {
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
