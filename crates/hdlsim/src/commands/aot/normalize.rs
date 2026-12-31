//! VHDL idiom normalization: rewrite common VHDL process shapes into the
//! equivalent Verilog-style IR the AOT backend already supports.
//!
//! Three patterns are recognized (all semantics-preserving):
//!
//! 1. **Clock generator**: `clk <= not clk after T;` lowers to
//!    `For(true) { AssignDelayed(clk, ~clk, T); Wait(Any clk) }`.
//!    Rewritten to `Delay(T, Assign(clk, ~clk))` with kind=Always — the
//!    same shape as Verilog `always #T clk = ~clk`, which the clock
//!    detector and the event-driven state machine already handle.
//!    Only applied when nothing else drives `clk` (the original wakes on
//!    any edge of `clk`, including edges from other drivers).
//!
//! 2. **Edge-guard process**: `process(clk) if rising_edge(clk) then …`
//!    lowers to sens=[Any clk] with an `If(Rising(clk), …)` body.
//!    Rewritten to sens=[Pos clk] with the guard stripped and
//!    initial=false — the sensitivity edge *is* the guard. At t=0 the
//!    guard is false (no edge has occurred), so not running the process
//!    at t=0 is equivalent. `falling_edge` maps to Neg symmetrically.
//!
//! 3. **Case normalization**: supported wildcard and range-only cases become
//!    priority if chains before capability checking and process flattening.
//!
//! Anything not matching the strict patterns is left untouched; the
//! capability check then rejects it and falls back to the interpreter.

use hdl_ir::elab::Flat;
use hdl_ir::value::UnOp;
use hdl_ir::{Edge, EdgeKind, Expr, ProcKind, Sens, SigId, Stmt};

/// Apply all recognized normalizations. Returns None when nothing changed.
pub fn normalize(flat: &Flat) -> Option<Flat> {
    let mut out = flat.clone();
    let drivers = collect_drivers(flat);
    let mut changed = false;
    for pid in 0..out.procs.len() {
        if normalize_clock_gen(&mut out, pid, &drivers) || normalize_guard_proc(&mut out, pid) {
            changed = true;
        }
    }
    if super::functions::normalize_flat(&mut out) {
        changed = true;
    }
    if super::casefold::normalize_flat(&mut out) {
        changed = true;
    }
    if super::delayed_const::normalize_flat(&mut out) {
        changed = true;
    }
    if super::wide_lhs_const::normalize_flat(&mut out) {
        changed = true;
    }
    if super::blockconst::normalize_flat(&mut out) {
        changed = true;
    }
    if super::memfile_read::normalize_flat(&mut out, &drivers) {
        changed = true;
    }
    changed.then_some(out)
}

/// Strip Spanned wrappers and single-statement Blocks.
fn unwrap_stmt(s: &Stmt) -> &Stmt {
    match s {
        Stmt::Spanned { inner, .. } => unwrap_stmt(inner),
        Stmt::Block(ss) if ss.len() == 1 => unwrap_stmt(&ss[0]),
        _ => s,
    }
}

/// True for Null, Spanned(Null), or an empty Block.
fn is_null_stmt(s: &Stmt) -> bool {
    match unwrap_stmt(s) {
        Stmt::Null => true,
        Stmt::Block(ss) => ss.is_empty(),
        _ => false,
    }
}

/// Collect the set of signals driven by each process and by continuous
/// assigns, for the clock-gen single-driver check.
fn collect_drivers(
    flat: &Flat,
) -> (
    Vec<std::collections::BTreeSet<SigId>>,
    std::collections::BTreeSet<SigId>,
) {
    let mut proc_drivers: Vec<std::collections::BTreeSet<SigId>> = flat
        .procs
        .iter()
        .map(|_| std::collections::BTreeSet::new())
        .collect();
    for (pid, proc) in flat.procs.iter().enumerate() {
        collect_driven_stmt(&proc.body, &mut proc_drivers[pid]);
    }
    let mut assign_drivers = std::collections::BTreeSet::new();
    for a in &flat.assigns {
        collect_lhs_base(&a.lhs, &mut assign_drivers);
    }
    (proc_drivers, assign_drivers)
}

fn collect_driven_stmt(s: &Stmt, out: &mut std::collections::BTreeSet<SigId>) {
    match s {
        Stmt::Spanned { inner, .. } => collect_driven_stmt(inner, out),
        Stmt::Block(ss) => {
            for s in ss {
                collect_driven_stmt(s, out);
            }
        }
        Stmt::If { cond: _, then, els } => {
            collect_driven_stmt(then, out);
            if let Some(e) = els {
                collect_driven_stmt(e, out);
            }
        }
        Stmt::Case {
            expr: _,
            items,
            default,
            ..
        } => {
            for (_, body) in items {
                collect_driven_stmt(body, out);
            }
            if let Some(d) = default {
                collect_driven_stmt(d, out);
            }
        }
        Stmt::Assign { lhs, .. }
        | Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. } => {
            collect_lhs_base(lhs, out);
        }
        Stmt::Delay { stmt, .. } => collect_driven_stmt(stmt, out),
        Stmt::Wait { body, .. } => collect_driven_stmt(body, out),
        Stmt::For {
            init, step, body, ..
        } => {
            collect_driven_stmt(init, out);
            collect_driven_stmt(step, out);
            collect_driven_stmt(body, out);
        }
        Stmt::Repeat { body, .. } => collect_driven_stmt(body, out),
        _ => {}
    }
}

fn collect_lhs_base(e: &Expr, out: &mut std::collections::BTreeSet<SigId>) {
    match e {
        Expr::Sig(sid) => {
            out.insert(*sid);
        }
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => collect_lhs_base(e, out),
        Expr::Concat(parts) => {
            for p in parts {
                collect_lhs_base(p, out);
            }
        }
        _ => {}
    }
}

/// Pure pattern match for the VHDL clock generator:
/// `For(true) { AssignDelayed(s, ~s, Lit(d)); Wait(Any s) }`.
/// Returns (clock signal, half period in fs) on match.
fn match_clock_gen(body: &Stmt) -> Option<(SigId, u64)> {
    let Stmt::For {
        init,
        cond,
        step,
        body: for_body,
    } = unwrap_stmt(body)
    else {
        return None;
    };
    if !is_null_stmt(init) || !is_null_stmt(step) {
        return None;
    }
    let Expr::Lit(v) = cond else {
        return None;
    };
    if v.to_u64() == Some(0) {
        return None;
    }
    let Stmt::Block(ss) = unwrap_stmt(for_body) else {
        return None;
    };
    if ss.len() != 2 {
        return None;
    }
    let (sid, delay_fs) = match_assign_delayed_toggle(&ss[0])?;
    let Stmt::Wait {
        sens,
        body: wait_body,
    } = unwrap_stmt(&ss[1])
    else {
        return None;
    };
    if !is_null_stmt(wait_body) || sens.len() != 1 {
        return None;
    }
    let e = &sens[0];
    if e.sig != sid || e.kind != EdgeKind::Any || e.iff.is_some() {
        return None;
    }
    Some((sid, delay_fs))
}

/// Match `AssignDelayed(Sig(s), Un(BNot, Sig(s)), Lit(d), transport=false)`.
fn match_assign_delayed_toggle(s: &Stmt) -> Option<(SigId, u64)> {
    let Stmt::AssignDelayed {
        lhs,
        rhs,
        delay,
        transport,
    } = unwrap_stmt(s)
    else {
        return None;
    };
    if *transport {
        return None;
    }
    let Expr::Sig(sid) = lhs else {
        return None;
    };
    let Expr::Un { op: UnOp::BNot, e } = rhs else {
        return None;
    };
    let Expr::Sig(rhs_sid) = &**e else {
        return None;
    };
    if rhs_sid != sid {
        return None;
    }
    let Expr::Lit(delay_v) = delay else {
        return None;
    };
    Some((*sid, delay_v.to_u64()?))
}

/// Rewrite a matched VHDL clock generator to the Verilog-style
/// `Delay(d, Assign(s, ~s))` with kind=Always. Only when nothing else
/// drives the clock (the original wakes on any edge of it).
fn normalize_clock_gen(
    flat: &mut Flat,
    pid: usize,
    drivers: &(
        Vec<std::collections::BTreeSet<SigId>>,
        std::collections::BTreeSet<SigId>,
    ),
) -> bool {
    let body = flat.procs[pid].body.clone();
    let Some((sid, delay_fs)) = match_clock_gen(&body) else {
        return false;
    };
    if drivers.1.contains(&sid) {
        return false;
    }
    for (other_pid, set) in drivers.0.iter().enumerate() {
        if other_pid != pid && set.contains(&sid) {
            return false;
        }
    }
    let toggle = Expr::Un {
        op: UnOp::BNot,
        e: Box::new(Expr::Sig(sid)),
    };
    flat.procs[pid].body = Stmt::Delay {
        time_fs: delay_fs,
        stmt: Box::new(Stmt::Assign {
            lhs: Expr::Sig(sid),
            rhs: toggle,
            nba: false,
        }),
    };
    flat.procs[pid].kind = ProcKind::Always;
    flat.procs[pid].sens = Sens::List(Vec::new());
    flat.procs[pid].initial = false;
    true
}

/// Pure pattern match for the edge-guard body:
/// `If(Rising/Falling(Sig(clk)), then, null-else)`.
/// Returns (edge kind, then-branch) on match.
fn match_guard_body(body: &Stmt, clk: SigId) -> Option<(EdgeKind, Stmt)> {
    let Stmt::If { cond, then, els } = unwrap_stmt(body) else {
        return None;
    };
    if let Some(els) = els {
        if !is_null_stmt(els) {
            return None;
        }
    }
    let (inner, kind) = match cond {
        Expr::Rising(inner) => (inner, EdgeKind::Pos),
        Expr::Falling(inner) => (inner, EdgeKind::Neg),
        _ => return None,
    };
    let Expr::Sig(sid) = &**inner else {
        return None;
    };
    if *sid != clk {
        return None;
    }
    Some((kind, (**then).clone()))
}

/// Rewrite `process(clk) if rising_edge(clk) then …` (sens=[Any clk]) to
/// sens=[Pos clk] with the guard stripped and initial=false: the
/// sensitivity edge *is* the guard, and at t=0 the guard is false.
fn normalize_guard_proc(flat: &mut Flat, pid: usize) -> bool {
    // Only VHDL process statements (kind=Always): an Initial-kind proc
    // runs at t=0 regardless of the initial flag, and switching its kind
    // would change restart semantics for stateful bodies.
    if flat.procs[pid].kind != ProcKind::Always {
        return false;
    }
    let Sens::List(edges) = &flat.procs[pid].sens else {
        return false;
    };
    if edges.len() != 1 {
        return false;
    }
    let e = &edges[0];
    if e.kind != EdgeKind::Any || e.iff.is_some() {
        return false;
    }
    let clk = e.sig;
    let body = flat.procs[pid].body.clone();
    let Some((kind, then)) = match_guard_body(&body, clk) else {
        return false;
    };
    flat.procs[pid].sens = Sens::List(vec![Edge {
        sig: clk,
        kind,
        iff: None,
    }]);
    flat.procs[pid].body = then;
    flat.procs[pid].initial = false;
    true
}
