//! Per-function dependence analysis for the continuous-assign worklist
//! (`sim/depend.rs`): purity and global-signal reads of every
//! `flat.functions` body, computed once per run. A call to a pure function
//! is classifiable — its dependence is the arguments' union the callee's
//! global reads; anything with value-affecting side effects (global writes,
//! waits, calls to impure/unknown callees) stays eager. Transcript-only
//! `report`/`assert` syscalls do not taint: they fire when the equivalent
//! process runs (LRM 11.6), exactly the worklist's wake rule.
//!
//! Child module of `sim::depend` so it can read the kernel's private
//! fields, the same pattern as `sim/bytecode/compile.rs`.

use super::FuncDep;
use crate::sim::Simulator;
use hdl_ir::elab::FlatFunc;
use hdl_ir::{Expr, SigId, Stmt};

impl Simulator {
    /// Dependence summaries for every function, with impurity propagated
    /// along call edges to a fixpoint (a recursive pure function stays
    /// pure; a cycle through an impure one does not).
    pub(super) fn compute_func_deps(&self) -> Vec<FuncDep> {
        let mut deps: Vec<FuncDep> = self.flat.functions.iter().map(func_dep_reads).collect();
        loop {
            let mut changed = false;
            for i in 0..deps.len() {
                if deps[i].pure && self.func_body_impure(i, &deps) {
                    deps[i].pure = false;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        deps
    }

    /// True when function `i`'s body may have side effects: a write to a
    /// global signal (id >= formal slots), a wait, or a call that is
    /// unknown or resolved to an impure function.
    pub(super) fn func_body_impure(&self, i: usize, deps: &[FuncDep]) -> bool {
        let f = &self.flat.functions[i];
        let mut calls = Vec::new();
        let mut driven = Vec::new();
        let mut impure = false;
        stmt_scan(&f.body, &mut calls, &mut driven, &mut impure);
        for (_, w) in &f.dyn_locals {
            expr_calls(w, &mut calls);
        }
        if driven.iter().any(|s| (*s as usize) >= f.slots.len()) {
            return true;
        }
        impure
            || calls
                .iter()
                .any(|name| match self.funcs.get(&name.to_ascii_lowercase()) {
                    // A kernel-internal pure builtin (`$const_idx` and
                    // friends) is a value computation, not a callee: it
                    // neither taints nor adds reads.
                    None => !kernel_pure_builtin(name),
                    Some(cands) => cands.iter().any(|&c| !deps[c].pure),
                })
    }
}

/// Initial summary for one function: global reads (ids >= the formal-slot
/// count; hidden/dyn slot ids over-approximate into this set, which is
/// safe — a spurious dep only costs a re-eval).
fn func_dep_reads(f: &FlatFunc) -> FuncDep {
    let mut reads = Vec::new();
    f.body.collect_sigs(&mut reads);
    for (_, w) in &f.dyn_locals {
        w.collect_sigs(&mut reads);
    }
    reads.retain(|s| (*s as usize) >= f.slots.len());
    reads.sort_unstable();
    reads.dedup();
    FuncDep { pure: true, reads }
}

/// Call names referenced by an expression.
fn expr_calls(e: &Expr, out: &mut Vec<String>) {
    match e {
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => {}
        Expr::Bin { l, r, .. } => {
            expr_calls(l, out);
            expr_calls(r, out);
        }
        Expr::Un { e, .. }
        | Expr::ToInt(e)
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::Resize { e, .. }
        | Expr::ToString { e, .. } => expr_calls(e, out),
        Expr::Cond { c, t, e } => {
            expr_calls(c, out);
            expr_calls(t, out);
            expr_calls(e, out);
        }
        Expr::Call { name, args, shapes } => {
            out.push(name.clone());
            for a in args {
                expr_calls(a, out);
            }
            for b in shapes {
                expr_calls(&b.lo, out);
                expr_calls(&b.asc, out);
            }
        }
        Expr::Concat(parts) => {
            for p in parts {
                expr_calls(p, out);
            }
        }
        Expr::Replicate { count, e } => {
            expr_calls(count, out);
            expr_calls(e, out);
        }
        Expr::Sel { e, msb, lsb } => {
            expr_calls(e, out);
            expr_calls(msb, out);
            expr_calls(lsb, out);
        }
        Expr::Idx { e, i } => {
            expr_calls(e, out);
            expr_calls(i, out);
        }
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) => expr_calls(e, out),
    }
}

/// Driven root of an lvalue: the `Sig` at the bottom of an Idx/Sel chain
/// (`mem[i] = x` drives `mem`); anything else is read.
fn lhs_root(e: &Expr, driven: &mut Vec<SigId>, calls: &mut Vec<String>) {
    match e {
        Expr::Sig(id) => driven.push(*id),
        Expr::Idx { e: x, .. } | Expr::Sel { e: x, .. } => lhs_root(x, driven, calls),
        Expr::Concat(parts) => {
            for p in parts {
                lhs_root(p, driven, calls);
            }
        }
        other => expr_calls(other, calls),
    }
}

/// Collect call names and driven roots from a statement; sets `impure`
/// for waits (legal in procedures only — a function containing one is
/// treated as side-effecting).
fn stmt_scan(s: &Stmt, calls: &mut Vec<String>, driven: &mut Vec<SigId>, impure: &mut bool) {
    match s {
        Stmt::Block(ss) => {
            for x in ss {
                stmt_scan(x, calls, driven, impure);
            }
        }
        Stmt::Spanned { inner, .. } | Stmt::Delay { stmt: inner, .. } => {
            stmt_scan(inner, calls, driven, impure)
        }
        Stmt::If { cond, then, els } => scan_if(cond, then, els.as_deref(), calls, driven, impure),
        Stmt::Case {
            expr,
            items,
            default,
            ..
        } => scan_case(expr, items, default.as_deref(), calls, driven, impure),
        Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
            scan_assign(lhs, rhs, calls, driven)
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => {
            lhs_root(lhs, driven, calls);
            expr_calls(rhs, calls);
            expr_calls(delay, calls);
        }
        Stmt::Deassign { lhs } => lhs_root(lhs, driven, calls),
        Stmt::SysCall { name, args, .. } => scan_syscall(name, args, calls),
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => scan_for(init, cond, step, body, calls, driven, impure),
        Stmt::Repeat { count, body } => {
            expr_calls(count, calls);
            stmt_scan(body, calls, driven, impure);
        }
        Stmt::ExprStmt(e) => expr_calls(e, calls),
        Stmt::Return(e) => expr_calls(e, calls),
        Stmt::Wait { .. } | Stmt::WaitUntil { .. } => *impure = true,
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Null => {}
    }
}

/// An `if` reads its condition and walks both branches.
fn scan_if(
    cond: &Expr,
    then: &Stmt,
    els: Option<&Stmt>,
    calls: &mut Vec<String>,
    driven: &mut Vec<SigId>,
    impure: &mut bool,
) {
    expr_calls(cond, calls);
    stmt_scan(then, calls, driven, impure);
    if let Some(e) = els {
        stmt_scan(e, calls, driven, impure);
    }
}

/// A `for` walks its init/step/body and reads the condition.
fn scan_for(
    init: &Stmt,
    cond: &Expr,
    step: &Stmt,
    body: &Stmt,
    calls: &mut Vec<String>,
    driven: &mut Vec<SigId>,
    impure: &mut bool,
) {
    stmt_scan(init, calls, driven, impure);
    expr_calls(cond, calls);
    stmt_scan(step, calls, driven, impure);
    stmt_scan(body, calls, driven, impure);
}

/// A case reads its selector, every choice expression, and walks every body.
fn scan_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    calls: &mut Vec<String>,
    driven: &mut Vec<SigId>,
    impure: &mut bool,
) {
    expr_calls(expr, calls);
    for (cs, b) in items {
        for c in cs {
            expr_calls(c, calls);
        }
        stmt_scan(b, calls, driven, impure);
    }
    if let Some(d) = default {
        stmt_scan(d, calls, driven, impure);
    }
}

/// An assignment drives its lvalue's root and reads its RHS.
fn scan_assign(lhs: &Expr, rhs: &Expr, calls: &mut Vec<String>, driven: &mut Vec<SigId>) {
    lhs_root(lhs, driven, calls);
    expr_calls(rhs, calls);
}

/// A system call is a potential side effect; its arguments are reads.
/// `report`/`assert` are value-inert (see [`value_inert_syscall`]): their
/// name is not pushed, so a function containing one keeps its static read
/// dependence — but the arguments' nested calls are still checked, so a
/// genuinely value-affecting callee inside the message still taints.
fn scan_syscall(name: &str, args: &[Expr], calls: &mut Vec<String>) {
    if !value_inert_syscall(name) {
        calls.push(name.to_string());
    }
    for a in args {
        expr_calls(a, calls);
    }
}

/// SysCalls whose only side effect is the transcript: they never change the
/// function's return value, and the concurrent statement's equivalent
/// process (LRM 11.6) runs the report exactly once per read-signal event —
/// which is the worklist's own wake rule. A transcript-only statement must
/// not force the eager classification (re-evaluate every wavefront): that
/// multiplies the report/assert firings beyond what the LRM pins down
/// (census tb_float_atan's zero-guard assert fired ~470× instead of once).
/// `uniform` is deliberately absent — its value depends on hidden RNG state
/// no read set covers, so it stays eager.
fn value_inert_syscall(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "report" || n == "assert"
}

/// Kernel-internal expression builtins the lowerer emits as `$`-prefixed
/// calls (`$const_idx` is a flattened-constant array read, `$array_size` an
/// array 'length, `$real_image` a real'image, `$phys_image` a physical
/// type'image). Users cannot write `$` in an identifier, so the prefix marks
/// them as kernel value computations: they read only their arguments and can
/// neither taint purity nor hide a global read. The list is closed — a
/// `$`-name outside it (e.g. `$now`, which changes between calls, or
/// `$textio_write`, which writes files) keeps the conservative eager
/// classification, and so does any future builtin until it is added here
/// with the same argument.
pub(super) fn kernel_pure_builtin(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == hdl_ir::internal_names::FUNC_CONST_IDX
        || lower == hdl_ir::internal_names::FUNC_ARRAY_SIZE
        || lower == hdl_ir::internal_names::FUNC_REAL_IMAGE
        || lower == hdl_ir::internal_names::FUNC_PHYS_IMAGE
}
