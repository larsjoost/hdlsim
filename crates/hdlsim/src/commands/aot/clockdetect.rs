//! Clock-driven compilation: detect synchronous designs and generate
//! direct evaluation loops instead of event-driven simulation.
//!
//! For designs with one or more clock generators (delay-based toggle)
//! where all other processes are edge-triggered on those clocks, we can
//! eliminate the event queue, edge detection, and process dispatch entirely.
//!
//! Multi-clock support: all clocks must share the same half-period and
//! toggle in phase. Processes sensitive to multiple clocks are rejected.
//!
//! Hand-written proof of concept on the 10M counter benchmark: 0.010s
//! vs 0.603s event-driven AOT vs 6.36s interpreter (636x speedup).

use hdl_ir::elab::Flat;
use hdl_ir::{EdgeKind, Expr, ProcKind, Sens, Stmt};

/// A single clock domain within a multi-clock design.
#[derive(Clone)]
pub struct ClockDef {
    /// Signal ID of the clock.
    pub clk_sig: u32,
    /// Process IDs sensitive to posedge of this clock.
    pub posedge_procs: Vec<usize>,
    /// Process IDs sensitive to negedge of this clock.
    pub negedge_procs: Vec<usize>,
    /// Stimulus process IDs that wait on posedge of this clock.
    pub posedge_stimulus_procs: Vec<usize>,
    /// Stimulus process IDs that wait on negedge of this clock.
    pub negedge_stimulus_procs: Vec<usize>,
}

/// Information about the detected clocks.
#[derive(Clone)]
pub struct ClockInfo {
    /// All detected clock domains (same half-period, in phase).
    pub clocks: Vec<ClockDef>,
    /// Half period in femtoseconds (shared by all clocks).
    pub half_period_fs: u64,
    /// Process IDs of clock generators (delay-based toggles).
    pub clock_gen_procs: Vec<usize>,
}

/// Detect whether a design is suitable for clock-driven compilation.
/// Returns ClockInfo if compatible, None otherwise.
pub fn detect_clock(flat: &Flat) -> Option<ClockInfo> {
    let generators = find_clock_generators(flat)?;
    if generators.is_empty() {
        return None;
    }

    // All clocks must share the same half-period.
    let half_period_fs = generators[0].1;
    if generators.iter().any(|(_, fs, _)| *fs != half_period_fs) {
        return None;
    }

    let clock_sig_to_idx: std::collections::HashMap<u32, usize> = generators
        .iter()
        .enumerate()
        .map(|(i, (sig, _, _))| (*sig, i))
        .collect();
    let clock_gen_procs: Vec<usize> = generators.iter().map(|(_, _, pid)| *pid).collect();

    let mut clocks: Vec<ClockDef> = generators
        .iter()
        .map(|(sig, _, _)| ClockDef {
            clk_sig: *sig,
            posedge_procs: Vec::new(),
            negedge_procs: Vec::new(),
            posedge_stimulus_procs: Vec::new(),
            negedge_stimulus_procs: Vec::new(),
        })
        .collect();

    classify_processes(flat, &clock_gen_procs, &clock_sig_to_idx, &mut clocks)?;

    // Must have at least one non-clock-generator process.
    if clocks.iter().all(|c| {
        c.posedge_procs.is_empty()
            && c.negedge_procs.is_empty()
            && c.posedge_stimulus_procs.is_empty()
            && c.negedge_stimulus_procs.is_empty()
    }) {
        return None;
    }

    Some(ClockInfo {
        clocks,
        half_period_fs,
        clock_gen_procs,
    })
}

/// Classify each non-clock-generator process by its clock sensitivity.
fn classify_processes(
    flat: &Flat,
    clock_gen_procs: &[usize],
    clock_sig_to_idx: &std::collections::HashMap<u32, usize>,
    clocks: &mut [ClockDef],
) -> Option<()> {
    for (pid, proc) in flat.procs.iter().enumerate() {
        if clock_gen_procs.contains(&pid) {
            continue;
        }

        match &proc.sens {
            Sens::List(edges) if edges.len() == 1 => {
                let &ci = clock_sig_to_idx.get(&edges[0].sig)?;
                match edges[0].kind {
                    EdgeKind::Pos => clocks[ci].posedge_procs.push(pid),
                    EdgeKind::Neg => clocks[ci].negedge_procs.push(pid),
                    EdgeKind::Any => return None,
                }
            }
            Sens::List(edges) if edges.is_empty() => {
                let (clk_sig, kind) = stimulus_clock_and_edge(&proc.body, clock_sig_to_idx)?;
                let ci = clock_sig_to_idx[&clk_sig];
                match kind {
                    EdgeKind::Pos => clocks[ci].posedge_stimulus_procs.push(pid),
                    EdgeKind::Neg => clocks[ci].negedge_stimulus_procs.push(pid),
                    EdgeKind::Any => return None,
                }
            }
            _ => return None,
        }
    }
    Some(())
}

/// Find all clock generators: processes whose body is a Delay followed by
/// a blocking assignment toggling a single signal, in an always loop.
fn find_clock_generators(flat: &Flat) -> Option<Vec<(u32, u64, usize)>> {
    let mut result = Vec::new();
    for (pid, proc) in flat.procs.iter().enumerate() {
        if !matches!(proc.kind, ProcKind::Always) {
            continue;
        }
        if let Some((sig, delay_fs)) = find_delay_toggle(&proc.body) {
            result.push((sig, delay_fs, pid));
        }
    }
    if result.is_empty() {
        None
    } else {
        Some(result)
    }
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

/// Analyze a stimulus process to find which clock it waits on and the
/// edge kind. Returns (clk_sig, edge_kind) if all waits are on the same
/// clock with the same edge kind, None otherwise.
fn stimulus_clock_and_edge(
    s: &Stmt,
    clock_sigs: &std::collections::HashMap<u32, usize>,
) -> Option<(u32, EdgeKind)> {
    let mut clk_sig: Option<u32> = None;
    let mut edge_kind: Option<EdgeKind> = None;
    collect_stimulus_waits(s, clock_sigs, &mut clk_sig, &mut edge_kind)?;
    Some((clk_sig?, edge_kind?))
}

/// Recursively collect clock signal and edge kind from Wait statements.
fn collect_stimulus_waits(
    s: &Stmt,
    clock_sigs: &std::collections::HashMap<u32, usize>,
    clk_sig: &mut Option<u32>,
    edge_kind: &mut Option<EdgeKind>,
) -> Option<()> {
    match s {
        Stmt::Spanned { inner, .. } => {
            collect_stimulus_waits(inner, clock_sigs, clk_sig, edge_kind)
        }
        Stmt::Block(ss) => {
            for s in ss {
                collect_stimulus_waits(s, clock_sigs, clk_sig, edge_kind)?;
            }
            Some(())
        }
        Stmt::If { then, els, .. } => {
            collect_stimulus_waits(then, clock_sigs, clk_sig, edge_kind)?;
            if let Some(e) = els {
                collect_stimulus_waits(e, clock_sigs, clk_sig, edge_kind)?;
            }
            Some(())
        }
        Stmt::Wait { sens, body } => {
            for e in sens {
                if !clock_sigs.contains_key(&e.sig) || e.kind == EdgeKind::Any {
                    return None;
                }
                match clk_sig {
                    None => *clk_sig = Some(e.sig),
                    Some(s) if *s != e.sig => return None, // Multiple clocks.
                    _ => {}
                }
                match edge_kind {
                    None => *edge_kind = Some(e.kind),
                    Some(k) if *k != e.kind => return None, // Mixed edges.
                    _ => {}
                }
            }
            collect_stimulus_waits(body, clock_sigs, clk_sig, edge_kind)
        }
        Stmt::Delay { .. } => None,
        Stmt::Repeat { body, .. } => collect_stimulus_waits(body, clock_sigs, clk_sig, edge_kind),
        _ => Some(()),
    }
}
