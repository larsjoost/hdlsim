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
use hdl_ir::{EdgeKind, Expr, ProcKind, Sens, Stmt};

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
    /// Stimulus process IDs that wait on posedge clk.
    pub posedge_stimulus_procs: Vec<usize>,
    /// Stimulus process IDs that wait on negedge clk.
    pub negedge_stimulus_procs: Vec<usize>,
    /// Process ID of the clock generator (delay-based toggle).
    pub clock_gen_proc: usize,
}

/// Detect whether a design is suitable for clock-driven compilation.
/// Returns ClockInfo if compatible, None otherwise.
pub fn detect_clock(flat: &Flat) -> Option<ClockInfo> {
    let (clk_sig, half_period_fs, clock_gen_proc) = find_clock_generator(flat)?;

    let mut posedge_procs = Vec::new();
    let mut negedge_procs = Vec::new();
    let mut posedge_stimulus_procs = Vec::new();
    let mut negedge_stimulus_procs = Vec::new();

    for (pid, proc) in flat.procs.iter().enumerate() {
        if pid == clock_gen_proc {
            continue;
        }

        match &proc.sens {
            Sens::List(edges) if edges.len() == 1 && edges[0].sig == clk_sig => {
                match edges[0].kind {
                    EdgeKind::Pos => posedge_procs.push(pid),
                    EdgeKind::Neg => negedge_procs.push(pid),
                    EdgeKind::Any => return None,
                }
            }
            Sens::List(edges) if edges.is_empty() => {
                match stimulus_edge_kind(&proc.body, clk_sig) {
                    Some(EdgeKind::Pos) => posedge_stimulus_procs.push(pid),
                    Some(EdgeKind::Neg) => negedge_stimulus_procs.push(pid),
                    _ => return None, // Mixed edges, no clock waits, or delays.
                }
            }
            _ => return None,
        }
    }

    if posedge_procs.is_empty()
        && negedge_procs.is_empty()
        && posedge_stimulus_procs.is_empty()
        && negedge_stimulus_procs.is_empty()
    {
        return None;
    }

    Some(ClockInfo {
        clk_sig,
        half_period_fs,
        posedge_procs,
        negedge_procs,
        posedge_stimulus_procs,
        negedge_stimulus_procs,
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

/// Check if a statement is a clock toggle: `Delay(t, Assign(sig, ~sig))`.
/// Also looks inside Blocks for common variants:
/// - `always begin #5 clk = ~clk; end` (single Delay in Block)
/// - `always begin #5; clk = ~clk; end` (Delay + Assign as separate stmts)
fn find_delay_toggle(s: &Stmt) -> Option<(u32, u64)> {
    match s {
        Stmt::Spanned { inner, .. } => find_delay_toggle(inner),
        Stmt::Block(ss) => match ss.len() {
            1 => find_delay_toggle(&ss[0]),
            2 => {
                let time_fs = match &ss[0] {
                    Stmt::Spanned { inner, .. } => match &**inner {
                        Stmt::Delay { time_fs, .. } => *time_fs,
                        _ => return None,
                    },
                    Stmt::Delay { time_fs, .. } => *time_fs,
                    _ => return None,
                };
                find_toggle_assign(&ss[1]).map(|sig| (sig, time_fs))
            }
            _ => None,
        },
        Stmt::Delay { time_fs, stmt } => find_toggle_assign(stmt).map(|sig| (sig, *time_fs)),
        _ => None,
    }
}

/// Check if a statement is `Assign(sig, Un(BNot, Sig(same_sig)))`.
/// Also looks inside single-statement Blocks.
fn find_toggle_assign(s: &Stmt) -> Option<u32> {
    match s {
        Stmt::Spanned { inner, .. } => find_toggle_assign(inner),
        Stmt::Block(ss) if ss.len() == 1 => find_toggle_assign(&ss[0]),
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

/// Analyze the edge kinds of all Wait statements in a stimulus process.
/// Returns Some(kind) if all waits are on the clock with the same edge kind,
/// None if waits are on other signals, have mixed edge kinds, or contain delays.
fn stimulus_edge_kind(s: &Stmt, clk_sig: u32) -> Option<EdgeKind> {
    let mut result: Option<EdgeKind> = None;
    collect_wait_edges(s, clk_sig, &mut result)?;
    result
}

/// Recursively collect edge kinds from Wait statements. Returns None if
/// any wait is on a non-clock signal, has Any edge, or if a Delay is found.
/// Returns Some(()) on success, updating `result` with the unified edge kind.
fn collect_wait_edges(s: &Stmt, clk_sig: u32, result: &mut Option<EdgeKind>) -> Option<()> {
    match s {
        Stmt::Spanned { inner, .. } => collect_wait_edges(inner, clk_sig, result),
        Stmt::Block(ss) => {
            for s in ss {
                collect_wait_edges(s, clk_sig, result)?;
            }
            Some(())
        }
        Stmt::If { then, els, .. } => {
            collect_wait_edges(then, clk_sig, result)?;
            if let Some(e) = els {
                collect_wait_edges(e, clk_sig, result)?;
            }
            Some(())
        }
        Stmt::Wait { sens, body } => {
            for e in sens {
                if e.sig != clk_sig || e.kind == EdgeKind::Any {
                    return None;
                }
                match result {
                    None => *result = Some(e.kind),
                    Some(k) if *k != e.kind => return None, // Mixed edges.
                    _ => {}
                }
            }
            collect_wait_edges(body, clk_sig, result)
        }
        Stmt::Delay { .. } => None, // Delays not supported in stimulus.
        Stmt::Repeat { body, .. } => collect_wait_edges(body, clk_sig, result),
        _ => Some(()),
    }
}
