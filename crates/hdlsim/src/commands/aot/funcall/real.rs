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
use hdl_ir::value::BinOp;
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

/// Real-field bit ranges of an aggregate (record/array) slot: the formals
/// carry them in `arg_real_ranges` (parallel, one inner entry per formal),
/// the locals in `local_real_ranges` ((slot, ranges) pairs). The return
/// slot has no recorded ranges — a record return travels whole and the
/// call site's signal typing decodes its fields.
fn slot_real_ranges(f: &FlatFunc, slot: usize) -> &[(u32, u32)] {
    if slot > 0 && slot <= f.arity {
        return f
            .arg_real_ranges
            .get(slot - 1)
            .map(|rr| rr.as_slice())
            .unwrap_or(&[]);
    }
    if slot > f.arity {
        if let Some((_, ranges)) = f
            .local_real_ranges
            .iter()
            .find(|(id, _)| *id as usize == slot)
        {
            return ranges.as_slice();
        }
    }
    &[]
}

/// Whether a whole-slot or field select read of an aggregate slot lands
/// on a recorded real field. `msb`/`lsb` must be constant and match a
/// recorded (lo, hi) pair exactly — the only field shape the real
/// codegen decodes.
fn sel_is_real_field(f: &FlatFunc, slot: usize, msb: u32, lsb: u32) -> bool {
    slot_real_ranges(f, slot)
        .iter()
        .any(|&(lo, hi)| lo == lsb && hi == msb)
}

/// Whether a function's return value is real-typed, resolving a call the
/// way the body codegen will (`find_callee`: earlier functions or proven
/// later leaves). `$mathreal` calls classify later, together with their
/// codegen — classifying them here first would emit a `0` literal at the
/// call site.
fn call_is_real(ctx: Option<(&Flat, usize)>, f: &FlatFunc, name: &str, args: &[Expr]) -> bool {
    let Some((flat, caller)) = ctx else {
        return false;
    };
    let arg_real = |arg: &Expr| expr_is_real(ctx, f, arg);
    super::lookup::find_callee(flat, name, args, &arg_real, caller)
        .and_then(|idx| flat.functions.get(idx))
        .is_some_and(|f| f.ret_ty == "real")
}

fn slot_is_real_ctx(ctx: Option<(&Flat, usize)>, f: &FlatFunc, slot: usize) -> bool {
    if slot_is_real(f, slot) {
        return true;
    }
    let Some((flat, _)) = ctx else {
        return false;
    };
    f.uplevel.iter().any(|&(shadow, enclosing)| {
        shadow as usize == slot && super::super::real::sig_is_real(flat, enclosing)
    })
}

/// Whether an expression inside a function body is real-typed. Mirrors the
/// process-context `real::expr_is_real`: only arithmetic propagates
/// realness, comparisons yield a 1-bit integer result.
pub(in super::super) fn expr_is_real(ctx: Option<(&Flat, usize)>, f: &FlatFunc, e: &Expr) -> bool {
    match e {
        Expr::Real(_) => true,
        Expr::Lit(v) => v.real,
        Expr::Sig(slot) => slot_is_real_ctx(ctx, f, *slot as usize),
        Expr::Sel { e, msb, lsb } => expr_sel_is_real(ctx, f, e, msb, lsb),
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
                || call_is_real(ctx, f, name, args)
        }
        _ => false,
    }
}

/// Slot of a base expression when it is a direct function-slot reference.
fn slot_of(e: &Expr) -> usize {
    match e {
        Expr::Sig(slot) => *slot as usize,
        _ => usize::MAX,
    }
}

fn expr_const(e: &Expr) -> Option<u32> {
    match e {
        Expr::Lit(v) => v.to_u64().map(|x| x as u32),
        Expr::Bin { op, l, r } => {
            let (a, b) = (expr_const(l)?, expr_const(r)?);
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Realness of a select whose base is a function slot: a whole-real
/// slot select must lie inside the single 64-bit pattern range; an
/// aggregate slot select must match a recorded real field exactly.
/// Field reads of non-real (or unrecorded) ranges are bit extracts
/// and classify integer.
fn expr_sel_is_real(
    ctx: Option<(&Flat, usize)>,
    f: &FlatFunc,
    base: &Expr,
    msb: &Expr,
    lsb: &Expr,
) -> bool {
    let slot = slot_of(base);
    if slot == usize::MAX {
        return false;
    }
    let (Some(m), Some(l)) = (expr_const(msb), expr_const(lsb)) else {
        return false;
    };
    if slot_is_real_ctx(ctx, f, slot) {
        return m >= l && m < 64 && (m - l + 1) == 64;
    }
    sel_is_real_field(f, slot, m, l)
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
