//! Real-typed slots in the AOT function subset.
//!
//! The process-context real classifier (`super::super::real`) keys on
//! `flat.signals` metadata; a function body's `Expr::Sig` nodes are frame
//! slots with no signal behind them. This module mirrors the classifier
//! over the function's own typing: the return slot's `ret_ty`, the
//! formals' `formal_types`, and the locals' `SignalIr::kind`.
//!
//! Reals travel as IEEE-754 bit patterns in the same `{ty}` slot as
//! integers (the same model real signals use), so the storage needs no
//! change — only the decode/encode boundaries do. Those live in
//! `aot::real`'s codegen, which dispatches here when generating a
//! function body.

use super::super::real::{is_real_arith, is_real_compare, is_real_unop};
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{Expr, SigKind};

/// Whether a function's slot holds an IEEE-754 real: slot 0 is the return
/// (typed by `ret_ty`), slots 1..=arity are formals (typed by
/// `formal_types`), beyond that the locals (`local_kinds`, parallel to the
/// frame's local sequence — hidden shape slots ride its front and are
/// empty in the AOT subset).
pub(super) fn slot_is_real(f: &FlatFunc, slot: usize) -> bool {
    if slot == 0 {
        return f.ret_ty == "real";
    }
    if slot <= f.arity {
        return f.formal_types.get(slot - 1).is_some_and(|t| t == "real");
    }
    let local_index = match slot.checked_sub(f.arity + 1) {
        Some(i) => i,
        None => return false,
    };
    f.local_kinds
        .get(local_index)
        .is_some_and(|k| *k == SigKind::Real)
}

/// Whether a function's return value is real-typed, resolving a call the
/// way the body codegen will (`find_callee`: earlier functions or proven
/// later leaves). `$mathreal` calls classify later, together with their
/// codegen — classifying them here first would emit a `0` literal at the
/// call site.
fn call_is_real(ctx: Option<(&Flat, usize)>, name: &str, nargs: usize) -> bool {
    let Some((flat, caller)) = ctx else {
        return false;
    };
    super::lookup::find_callee(flat, name, nargs, caller)
        .and_then(|idx| flat.functions.get(idx))
        .is_some_and(|f| f.ret_ty == "real")
}

/// Whether an expression inside a function body is real-typed. Mirrors the
/// process-context `real::expr_is_real`: only arithmetic propagates
/// realness, comparisons yield a 1-bit integer result.
pub(super) fn expr_is_real(ctx: Option<(&Flat, usize)>, f: &FlatFunc, e: &Expr) -> bool {
    match e {
        Expr::Real(_) => true,
        Expr::Lit(v) => v.real,
        Expr::Sig(slot) => slot_is_real(f, *slot as usize),
        Expr::Signed(inner) | Expr::Stream { e: inner, .. } => expr_is_real(ctx, f, inner),
        Expr::Resize { e: inner, .. } => expr_is_real(ctx, f, inner),
        Expr::Bin { op, l, r } => {
            is_real_arith(*op) && (expr_is_real(ctx, f, l) || expr_is_real(ctx, f, r))
        }
        Expr::Un { op, e: inner } => is_real_unop(*op) && expr_is_real(ctx, f, inner),
        Expr::Cond { c, t, e } => {
            expr_is_real(ctx, f, c) || expr_is_real(ctx, f, t) || expr_is_real(ctx, f, e)
        }
        Expr::Call { name, args, .. } => {
            // `$mathreal::` calls are the builtin ieee.math_real
            // transcendentals — the lowerer routes only real-typed calls to
            // the rewrite (a bodied user overload shadows it), so a table
            // hit is always real. User calls resolve below.
            super::super::real::mathreal_op(name, args.len()).is_some()
                || call_is_real(ctx, name, args.len())
        }
        _ => false,
    }
}

/// Width of a real-typed function-body expression: 64 for the f64 bit
/// pattern, 1 for comparisons. The slot-typed mirror of the process-context
/// override (`real::expr_width_override`) — without it the integer multiply
/// formula (l + r + 1 bits) reads `real * real` as a 129-bit product and
/// the wide-argument proof rejects it.
pub(super) fn expr_width_if_real(
    ctx: Option<(&Flat, usize)>,
    f: &FlatFunc,
    e: &Expr,
) -> Option<usize> {
    if !expr_is_real(ctx, f, e) {
        return None;
    }
    if let Expr::Bin { op, .. } = e {
        if is_real_compare(*op) {
            return Some(1);
        }
    }
    Some(64)
}
