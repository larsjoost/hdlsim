//! Clock-driven compilation: detect synchronous designs and generate
//! direct evaluation loops instead of event-driven simulation.
//!
//! For designs with a single clock generator (delay-based toggle) where
//! all other processes are edge-triggered on that clock, we can eliminate
//! the event queue, edge detection, and process dispatch entirely.
//!
//! Hand-written proof of concept on the 10M counter benchmark: 0.010s
//! vs 0.603s event-driven AOT vs 6.36s interpreter (636x speedup).

use hdl_ir::elab::Flat;
use hdl_ir::{Expr, ProcKind, Sens, Stmt};

/// Information about the detected clock.
#[derive(Clone)]
pub struct ClockInfo {
    /// Signal ID of the clock.
    pub clk_sig: u32,
    /// Half period in femtoseconds (time between edges).
    pub half_period_fs: u64,
    /// Process IDs sensitive to posedge clk.
    pub posedge_procs: Vec<usize>,
    /// Process IDs sensitive to negedge clk.
    pub negedge_procs: Vec<usize>,
    /// Process IDs that are initial/stimulus (wait on clock edges).
    pub stimulus_procs: Vec<usize>,
    /// Process ID of the clock generator (delay-based toggle).
    pub clock_gen_proc: usize,
}

/// Detect whether a design is suitable for clock-driven compilation.
/// Returns ClockInfo if compatible, None otherwise.
pub fn detect_clock(flat: &Flat) -> Option<ClockInfo> {
    let (clk_sig, half_period_fs, clock_gen_proc) = find_clock_generator(flat)?;

    let mut posedge_procs = Vec::new();
    let mut negedge_procs = Vec::new();
    let mut stimulus_procs = Vec::new();

    for (pid, proc) in flat.procs.iter().enumerate() {
        if pid == clock_gen_proc {
            continue;
        }

        match &proc.sens {
            Sens::List(edges) if edges.len() == 1 && edges[0].sig == clk_sig => {
                match edges[0].kind {
                    hdl_ir::EdgeKind::Pos => posedge_procs.push(pid),
                    hdl_ir::EdgeKind::Neg => negedge_procs.push(pid),
                    hdl_ir::EdgeKind::Any => return None,
                }
            }
            Sens::List(edges)
                if edges.is_empty() && proc_has_only_clock_waits(&proc.body, clk_sig) =>
            {
                stimulus_procs.push(pid);
            }
            Sens::List(edges) if edges.is_empty() => {
                return None;
            }
            _ => return None,
        }
    }

    if posedge_procs.is_empty() && negedge_procs.is_empty() && stimulus_procs.is_empty() {
        return None;
    }

    Some(ClockInfo {
        clk_sig,
        half_period_fs,
        posedge_procs,
        negedge_procs,
        stimulus_procs,
        clock_gen_proc,
    })
}

/// Find the clock generator: a process whose body is a Delay followed by
/// a blocking assignment toggling a single signal, in an always loop.
fn find_clock_generator(flat: &Flat) -> Option<(u32, u64, usize)> {
    for (pid, proc) in flat.procs.iter().enumerate() {
        if !matches!(proc.kind, ProcKind::Always) {
            continue;
        }
        if let Some((sig, delay_fs)) = find_delay_toggle(&proc.body) {
            return Some((sig, delay_fs, pid));
        }
    }
    None
}

/// Check if a statement is `Delay(t, Assign(sig, ~sig))` — a clock toggle.
fn find_delay_toggle(s: &Stmt) -> Option<(u32, u64)> {
    match s {
        Stmt::Spanned { inner, .. } => find_delay_toggle(inner),
        Stmt::Delay { time_fs, stmt } => find_toggle_assign(stmt).map(|sig| (sig, *time_fs)),
        _ => None,
    }
}

/// Check if a statement is `Assign(sig, Un(BNot, Sig(same_sig)))`.
fn find_toggle_assign(s: &Stmt) -> Option<u32> {
    match s {
        Stmt::Spanned { inner, .. } => find_toggle_assign(inner),
        Stmt::Assign {
            lhs,
            rhs,
            nba: false,
        } => {
            let Expr::Sig(lhs_sid) = lhs else {
                return None;
            };
            let Expr::Un {
                op: hdl_ir::value::UnOp::BNot,
                e,
            } = rhs
            else {
                return None;
            };
            let Expr::Sig(rhs_sid) = &**e else {
                return None;
            };
            if lhs_sid == rhs_sid {
                Some(*lhs_sid)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Check that all Wait statements in a process body wait only on the
/// given clock signal.
fn proc_has_only_clock_waits(s: &Stmt, clk_sig: u32) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => proc_has_only_clock_waits(inner, clk_sig),
        Stmt::Block(ss) => ss.iter().all(|s| proc_has_only_clock_waits(s, clk_sig)),
        Stmt::If { then, els, .. } => {
            proc_has_only_clock_waits(then, clk_sig)
                && els
                    .as_deref()
                    .is_none_or(|e| proc_has_only_clock_waits(e, clk_sig))
        }
        Stmt::Wait { sens, body } => {
            sens.iter().all(|e| e.sig == clk_sig) && proc_has_only_clock_waits(body, clk_sig)
        }
        Stmt::Delay { .. } => false,
        Stmt::Repeat { body, .. } => proc_has_only_clock_waits(body, clk_sig),
        _ => true,
    }
}
