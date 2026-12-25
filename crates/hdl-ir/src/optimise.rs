//! Post-elaboration dead-code elimination — backs `hdlsim run --optimise`.
//!
//! After elaboration the flat design still carries everything the source
//! declared, including signals nothing ever reads and processes that only
//! drive those. The kernel allocates and schedules every signal and wakes
//! every process, so pruning the dead part makes runs faster without
//! changing any observable value: a signal that is never read (and not
//! watched) cannot influence anything, and neither can a process whose
//! writes are all dead and that has no side effects.
//!
//! Liveness is a backward fixpoint from the roots:
//! - watched signals/processes (the `--watch`/`--when`/`--examine`/
//!   `--trace-assign` name patterns, matched with the same exact-then-
//!   dot-suffix case-insensitive rule the kernel's probes use);
//! - internal `__`-prefixed signals (kernel bookkeeping such as the
//!   `__objmem_` class tables);
//! - processes with side effects (any system call, procedural continuous
//!   assign, `deassign`, or a bare task call) — their observable behavior
//!   survives even when they write only dead signals.
//!
//! A process is live when it drives a live signal; a continuous assign is
//! live when its target is live; a live process/assign makes everything it
//! reads (including sensitivity-list edges) live. Iterate to a fixpoint,
//! then drop the rest and remap the survivors' signal ids. Function bodies
//! live in slot space (args then locals), so they need no remapping.

use crate::elab::{remap_expr, remap_stmt, Flat, FlatAssign, FlatProc, FlatSigId};
use crate::ir::{Edge, Expr, Sens, ShapeBind, SigId, Stmt};
use std::collections::{HashMap, HashSet};

/// What [`optimise`] removed (names in elaboration order) and kept.
#[derive(Clone, Debug, Default)]
pub struct OptimiseReport {
    pub removed_signals: Vec<String>,
    pub removed_procs: Vec<String>,
    /// Continuous assigns removed, named by their target's root signal.
    pub removed_assigns: Vec<String>,
    pub kept_signals: usize,
    pub kept_procs: usize,
}

/// Prune dead signals/processes/assigns from `flat` in place and report
/// what was removed. `keep_patterns` are the probe name patterns that must
/// survive (see module docs). Ids in the surviving procs/assigns are
/// remapped into the compacted signal space.
pub fn optimise(flat: &mut Flat, keep_patterns: &[String]) -> OptimiseReport {
    let (keep_sig, keep_proc) = resolve_keep(flat, keep_patterns);
    let procs: Vec<ProcUse> = flat.procs.iter().map(ProcUse::of).collect();
    let assigns: Vec<AssignUse> = flat.assigns.iter().map(AssignUse::of).collect();
    let (keep_sig, keep_proc, keep_assign) = liveness(keep_sig, keep_proc, &procs, &assigns);
    rebuild(flat, &keep_sig, &keep_proc, &keep_assign)
}

/// Display names of flat processes, parallel to `procs`: `<scope>.<label>`
/// or `<scope>.p<N>` (1-based per-scope counter in elaboration order) — the
/// names `--watch`/`--list-processes` resolve against. Shared with
/// `hdl-sim`'s `process_entries`, which lists them.
pub fn proc_display_names(procs: &[FlatProc]) -> Vec<String> {
    let mut ord: HashMap<&str, usize> = HashMap::new();
    let mut used: HashMap<&str, HashSet<String>> = HashMap::new();
    procs
        .iter()
        .map(|p| proc_name(p, &mut ord, &mut used))
        .collect()
}

/// One process's display name (see [`proc_display_names`]).
fn proc_name<'a>(
    p: &'a FlatProc,
    ord: &mut HashMap<&'a str, usize>,
    used: &mut HashMap<&'a str, HashSet<String>>,
) -> String {
    let bare = if p.label.is_empty() {
        let n = ord.entry(p.scope.as_str()).or_insert(1);
        let name = format!("p{n}");
        *n += 1;
        name
    } else if used.entry(p.scope.as_str()).or_default().contains(&p.label) {
        // Duplicate label in one scope (illegal VHDL, defensive):
        // disambiguate by anonymous ordinal.
        let n = ord.entry(p.scope.as_str()).or_insert(1);
        let name = format!("{}_{}", p.label, *n + 1);
        *n += 1;
        name
    } else {
        used.entry(p.scope.as_str())
            .or_default()
            .insert(p.label.clone());
        p.label.clone()
    };
    if p.scope.is_empty() {
        bare
    } else {
        format!("{}.{}", p.scope, bare)
    }
}

/// Exact-then-dot-suffix case-insensitive match of `pattern` against
/// `names`, returning the matched indexes — the same rule the kernel's
/// watch/probe resolution uses (`dut.q` matches `tb.dut.q`).
fn match_names(names: &[String], pattern: &str) -> Vec<usize> {
    let key = pattern.to_ascii_lowercase();
    let exact: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.to_ascii_lowercase() == key)
        .map(|(i, _)| i)
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    let suffix = format!(".{key}");
    names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.to_ascii_lowercase().ends_with(&suffix))
        .map(|(i, _)| i)
        .collect()
}

/// Resolve the keep patterns against signals first, then processes (a name
/// matching both prefers the signal, like `--watch`), plus the internal
/// `__` signals. Returns (kept signal ids, kept process ids).
fn resolve_keep(flat: &Flat, patterns: &[String]) -> (HashSet<FlatSigId>, HashSet<u32>) {
    let sig_names: Vec<String> = flat.signals.iter().map(|s| s.name.clone()).collect();
    let proc_names = proc_display_names(&flat.procs);
    let mut keep_sig: HashSet<FlatSigId> = HashSet::new();
    let mut keep_proc: HashSet<u32> = HashSet::new();
    for pat in patterns {
        let p = pat.trim();
        if p.is_empty() {
            continue;
        }
        let hits = match_names(&sig_names, p);
        if !hits.is_empty() {
            keep_sig.extend(hits.iter().map(|&i| i as FlatSigId));
        } else {
            keep_proc.extend(match_names(&proc_names, p).iter().map(|&i| i as u32));
        }
    }
    for (i, s) in flat.signals.iter().enumerate() {
        if s.origin != crate::ir::SignalOrigin::Normal {
            keep_sig.insert(i as FlatSigId);
        }
    }
    (keep_sig, keep_proc)
}

/// One statement/expression's signal usage: read ids, written ids, and
/// whether the subtree has observable side effects.
#[derive(Default)]
struct Use {
    reads: Vec<SigId>,
    writes: Vec<SigId>,
    side: bool,
}

/// One process's usage plus its sensitivity-list signals.
struct ProcUse {
    u: Use,
    sens: Vec<SigId>,
}

/// One continuous assign's usage plus its target's root signal.
struct AssignUse {
    u: Use,
    lhs: SigId,
}

impl ProcUse {
    fn of(p: &FlatProc) -> Self {
        let mut u = Use::default();
        let mut sens = Vec::new();
        if let Sens::List(es) = &p.sens {
            for e in es {
                sens.push(e.sig);
            }
            u.edges(es);
        }
        u.stmt(&p.body);
        ProcUse { u, sens }
    }
}

impl AssignUse {
    fn of(a: &FlatAssign) -> Self {
        let mut u = Use::default();
        u.lhs(&a.lhs);
        u.expr(&a.rhs);
        let lhs = root_sig(&a.lhs).unwrap_or_else(|| u.writes.first().copied().unwrap_or(0));
        AssignUse { u, lhs }
    }
}

impl Use {
    fn expr(&mut self, e: &Expr) {
        e.collect_sigs(&mut self.reads);
    }

    fn edges(&mut self, es: &[Edge]) {
        for e in es {
            self.reads.push(e.sig);
            if let Some(c) = &e.iff {
                self.expr(c);
            }
        }
    }

    /// An assignment target: the root signal is written, the index/bounds
    /// expressions of selects are read. Anything else (e.g. a concat
    /// target) is conservatively counted as both.
    fn lhs(&mut self, e: &Expr) {
        match e {
            Expr::Sig(s) => self.writes.push(*s),
            Expr::Sel { e, msb, lsb } => {
                self.expr(msb);
                self.expr(lsb);
                self.lhs(e);
            }
            Expr::Idx { e, i } => {
                self.expr(i);
                self.lhs(e);
            }
            other => {
                other.collect_sigs(&mut self.reads);
                other.collect_sigs(&mut self.writes);
            }
        }
    }

    fn call_args(&mut self, args: &[Expr], shapes: &[ShapeBind]) {
        for a in args {
            self.expr(a);
        }
        for b in shapes {
            self.expr(&b.lo);
            self.expr(&b.asc);
            for (lo, n) in &b.dims {
                self.expr(lo);
                self.expr(n);
            }
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::If { .. }
            | Stmt::Case { .. }
            | Stmt::Block(_)
            | Stmt::For { .. }
            | Stmt::Repeat { .. }
            | Stmt::Delay { .. }
            | Stmt::Spanned { .. } => self.stmt_nested(s),
            _ => self.stmt_simple(s),
        }
    }

    /// The leaf statements: assignments, calls, waits, return, null.
    fn stmt_simple(&mut self, s: &Stmt) {
        match s {
            Stmt::Assign { lhs, rhs, .. } => {
                self.lhs(lhs);
                self.expr(rhs);
            }
            Stmt::AssignDelayed {
                lhs, rhs, delay, ..
            } => self.delayed(lhs, rhs, delay),
            Stmt::ProcContAssign { lhs, rhs } => {
                self.side = true;
                self.lhs(lhs);
                self.expr(rhs);
            }
            Stmt::Deassign { lhs } => {
                self.side = true;
                self.lhs(lhs);
            }
            Stmt::SysCall { args, shapes, .. } => {
                self.side = true;
                self.call_args(args, shapes);
            }
            Stmt::ExprStmt(Expr::Call { args, shapes, .. }) => {
                // A bare task call may write through inout formals.
                self.side = true;
                self.call_args(args, shapes);
            }
            Stmt::ExprStmt(e) => self.expr(e),
            Stmt::Wait { sens, body } => {
                self.edges(sens);
                self.stmt(body);
            }
            Stmt::WaitUntil {
                cond,
                sens,
                timeout,
            } => {
                self.edges(sens);
                if let Some(c) = cond {
                    self.expr(c);
                }
                if let Some(t) = timeout {
                    self.expr(t);
                }
            }
            Stmt::Return(e) => self.expr(e),
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Null => {}
            _ => {}
        }
    }

    fn delayed(&mut self, lhs: &Expr, rhs: &Expr, delay: &Expr) {
        self.lhs(lhs);
        self.expr(rhs);
        self.expr(delay);
    }

    /// The nesting statements: if/case/block/loops/delay/span wrappers.
    fn stmt_nested(&mut self, s: &Stmt) {
        match s {
            Stmt::If { cond, then, els } => {
                self.expr(cond);
                self.stmt(then);
                if let Some(e) = els {
                    self.stmt(e);
                }
            }
            Stmt::Case {
                expr,
                items,
                default,
                ..
            } => {
                self.expr(expr);
                for (cs, b) in items {
                    for c in cs {
                        self.expr(c);
                    }
                    self.stmt(b);
                }
                if let Some(d) = default {
                    self.stmt(d);
                }
            }
            Stmt::Block(ss) => {
                for s in ss {
                    self.stmt(s);
                }
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                self.stmt(init);
                self.expr(cond);
                self.stmt(step);
                self.stmt(body);
            }
            Stmt::Repeat { count, body } => {
                self.expr(count);
                self.stmt(body);
            }
            Stmt::Delay { stmt, .. } => self.stmt(stmt),
            Stmt::Spanned { inner, .. } => self.stmt(inner),
            _ => {}
        }
    }
}

/// The root signal of an assignment target (`a`, `a[i]`, `a[msb:lsb]`).
fn root_sig(e: &Expr) -> Option<SigId> {
    match e {
        Expr::Sig(s) => Some(*s),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => root_sig(e),
        _ => None,
    }
}

/// The liveness fixpoint: grow the keep sets until stable. A process is
/// kept when it has side effects or drives a kept signal; an assign is
/// kept when its target is kept; kept code makes everything it references
/// kept (the write side included — kept code still references those ids).
fn liveness(
    mut keep_sig: HashSet<FlatSigId>,
    mut keep_proc: HashSet<u32>,
    procs: &[ProcUse],
    assigns: &[AssignUse],
) -> (HashSet<FlatSigId>, HashSet<u32>, Vec<bool>) {
    let mut keep_assign = vec![false; assigns.len()];
    loop {
        let mut changed = false;
        for (pid, u) in procs.iter().enumerate() {
            if keep_proc.contains(&(pid as u32)) {
                continue;
            }
            if u.u.side || u.u.writes.iter().any(|w| keep_sig.contains(w)) {
                keep_proc.insert(pid as u32);
                changed = true;
            }
        }
        for (aid, u) in assigns.iter().enumerate() {
            if !keep_assign[aid] && keep_sig.contains(&u.lhs) {
                keep_assign[aid] = true;
                changed = true;
            }
        }
        for (pid, u) in procs.iter().enumerate() {
            if keep_proc.contains(&(pid as u32)) {
                for s in u.u.reads.iter().chain(&u.u.writes).chain(&u.sens) {
                    changed |= keep_sig.insert(*s);
                }
            }
        }
        for (aid, u) in assigns.iter().enumerate() {
            if keep_assign[aid] {
                changed |= keep_sig.insert(u.lhs);
                for s in &u.u.reads {
                    changed |= keep_sig.insert(*s);
                }
            }
        }
        if !changed {
            break;
        }
    }
    (keep_sig, keep_proc, keep_assign)
}

/// Compact the flat design to the keep sets, remapping signal ids, and
/// build the removal report.
fn rebuild(
    flat: &mut Flat,
    keep_sig: &HashSet<FlatSigId>,
    keep_proc: &HashSet<u32>,
    keep_assign: &[bool],
) -> OptimiseReport {
    let map = compact_signals(flat, keep_sig);
    let (new_procs, removed_procs) = rebuild_procs(flat, keep_proc, &map);
    let (new_assigns, removed_assigns) = rebuild_assigns(flat, keep_assign, &map);
    let removed_signals = removed_signal_names(flat, keep_sig);
    flat.signals = flat
        .signals
        .iter()
        .enumerate()
        .filter(|(i, _)| keep_sig.contains(&(*i as FlatSigId)))
        .map(|(_, s)| s.clone())
        .collect();
    flat.procs = new_procs;
    flat.assigns = new_assigns;
    OptimiseReport {
        removed_signals,
        removed_procs,
        removed_assigns,
        kept_signals: flat.signals.len(),
        kept_procs: flat.procs.len(),
    }
}

/// The old→new signal id map: kept signals are compacted in order; removed
/// ids keep their old (out-of-range) index, so an analysis bug that leaves
/// a reference behind fails loudly instead of corrupting silently.
fn compact_signals(flat: &Flat, keep_sig: &HashSet<FlatSigId>) -> Vec<FlatSigId> {
    let mut map = vec![0 as FlatSigId; flat.signals.len()];
    let mut next = 0;
    for (i, slot) in map.iter_mut().enumerate() {
        if keep_sig.contains(&(i as FlatSigId)) {
            *slot = next;
            next += 1;
        } else {
            *slot = i as FlatSigId;
        }
    }
    map
}

/// Kept processes remapped through `map`, plus the removed display names.
fn rebuild_procs(
    flat: &Flat,
    keep_proc: &HashSet<u32>,
    map: &[FlatSigId],
) -> (Vec<FlatProc>, Vec<String>) {
    let proc_names = proc_display_names(&flat.procs);
    let mut new_procs = Vec::with_capacity(keep_proc.len());
    let mut removed_procs = Vec::new();
    for (pid, p) in flat.procs.iter().enumerate() {
        if keep_proc.contains(&(pid as u32)) {
            new_procs.push(FlatProc {
                kind: p.kind,
                sens: remap_sens(&p.sens, map),
                body: remap_stmt(&p.body, map),
                label: p.label.clone(),
                origin: p.origin.clone(),
                scope: p.scope.clone(),
                initial: p.initial,
            });
        } else {
            removed_procs.push(proc_names[pid].clone());
        }
    }
    (new_procs, removed_procs)
}

/// Kept assigns remapped through `map`, plus the removed targets' names.
fn rebuild_assigns(
    flat: &Flat,
    keep_assign: &[bool],
    map: &[FlatSigId],
) -> (Vec<FlatAssign>, Vec<String>) {
    let mut new_assigns = Vec::with_capacity(keep_assign.iter().filter(|k| **k).count());
    let mut removed_assigns = Vec::new();
    for (aid, a) in flat.assigns.iter().enumerate() {
        if keep_assign[aid] {
            new_assigns.push(FlatAssign {
                lhs: remap_expr(&a.lhs, map),
                rhs: remap_expr(&a.rhs, map),
                at: a.at.clone(),
            });
        } else {
            let name = root_sig(&a.lhs)
                .map(|s| flat.signals[s as usize].name.clone())
                .unwrap_or_else(|| "<expr>".to_string());
            removed_assigns.push(name);
        }
    }
    (new_assigns, removed_assigns)
}

/// Names of the removed signals, in elaboration order.
fn removed_signal_names(flat: &Flat, keep_sig: &HashSet<FlatSigId>) -> Vec<String> {
    flat.signals
        .iter()
        .enumerate()
        .filter(|(i, _)| !keep_sig.contains(&(*i as FlatSigId)))
        .map(|(_, s)| s.name.clone())
        .collect()
}

/// Remap a sensitivity spec through the old→new signal map.
fn remap_sens(sens: &Sens, map: &[FlatSigId]) -> Sens {
    match sens {
        Sens::List(es) => Sens::List(
            es.iter()
                .map(|e| Edge {
                    sig: map[e.sig as usize],
                    kind: e.kind,
                    iff: e.iff.as_ref().map(|c| remap_expr(c, map)),
                })
                .collect(),
        ),
        Sens::All => Sens::All,
    }
}

#[cfg(test)]
mod tests;
