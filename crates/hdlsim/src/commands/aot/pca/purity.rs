//! Value-side-effect analysis for functions called by procedural continuous assigns.

use super::super::{expr, funcall, real};
use super::walk_stmt;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::internal_names::{FUNC_ARRAY_SIZE, FUNC_CONST_IDX, FUNC_PHYS_IMAGE, FUNC_REAL_IMAGE};
use hdl_ir::{Expr, ShapeBind, Stmt};
use std::collections::BTreeSet;

pub(super) fn function_value_safe(flat: &Flat, index: usize) -> bool {
    function_safe(flat, index, &mut BTreeSet::new())
}

fn function_safe(flat: &Flat, index: usize, visiting: &mut BTreeSet<usize>) -> bool {
    if !visiting.insert(index) {
        return true;
    }
    let safe = flat.functions.get(index).is_some_and(|f| {
        let mut driven = Vec::new();
        f.body.collect_written(&mut driven);
        if driven.iter().any(|s| *s as usize >= f.slots.len()) {
            return false;
        }
        let mut safe = stmt_safe(flat, index, f, &f.body, visiting);
        for (_, width) in &f.dyn_locals {
            safe &= expr_safe(flat, index, f, width, visiting);
        }
        safe
    });
    visiting.remove(&index);
    safe
}

fn stmt_safe(
    flat: &Flat,
    caller: usize,
    f: &FlatFunc,
    stmt: &Stmt,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    let mut safe = true;
    walk_stmt(stmt, &mut |stmt| {
        safe &= match stmt {
            Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
                expr_safe(flat, caller, f, lhs, visiting)
                    && expr_safe(flat, caller, f, rhs, visiting)
            }
            Stmt::AssignDelayed {
                lhs, rhs, delay, ..
            } => {
                expr_safe(flat, caller, f, lhs, visiting)
                    && expr_safe(flat, caller, f, rhs, visiting)
                    && expr_safe(flat, caller, f, delay, visiting)
            }
            Stmt::Deassign { lhs } => expr_safe(flat, caller, f, lhs, visiting),
            Stmt::SysCall { name, args, .. } => {
                value_inert_syscall(name)
                    && args
                        .iter()
                        .all(|arg| expr_safe(flat, caller, f, arg, visiting))
            }
            Stmt::If { cond, .. } | Stmt::For { cond, .. } => {
                expr_safe(flat, caller, f, cond, visiting)
            }
            Stmt::Case { expr, items, .. } => {
                expr_safe(flat, caller, f, expr, visiting)
                    && items.iter().all(|(choices, _)| {
                        choices
                            .iter()
                            .all(|choice| expr_safe(flat, caller, f, choice, visiting))
                    })
            }
            Stmt::Repeat { count, .. } => expr_safe(flat, caller, f, count, visiting),
            Stmt::ExprStmt(e) => expr_safe(flat, caller, f, e, visiting),
            Stmt::Return(e) => expr_safe(flat, caller, f, e.as_ref(), visiting),
            Stmt::Wait { .. } | Stmt::WaitUntil { .. } => false,
            _ => true,
        };
    });
    safe
}

fn value_inert_syscall(name: &str) -> bool {
    name.eq_ignore_ascii_case("report") || name.eq_ignore_ascii_case("assert")
}

fn expr_safe(
    flat: &Flat,
    caller: usize,
    f: &FlatFunc,
    e: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    match e {
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => true,
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::ToInt(e)
        | Expr::Resize { e, .. }
        | Expr::Stream { e, .. }
        | Expr::ToString { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e) => expr_safe(flat, caller, f, e, visiting),
        Expr::Bin { l, r, .. } => {
            expr_safe(flat, caller, f, l, visiting) && expr_safe(flat, caller, f, r, visiting)
        }
        Expr::Cond { c, t, e } => {
            expr_safe(flat, caller, f, c, visiting)
                && expr_safe(flat, caller, f, t, visiting)
                && expr_safe(flat, caller, f, e, visiting)
        }
        Expr::Call { name, args, shapes } => {
            call_safe(flat, caller, f, name, args, shapes, visiting)
        }
        Expr::Concat(parts) => parts
            .iter()
            .all(|part| expr_safe(flat, caller, f, part, visiting)),
        Expr::Replicate { count, e } => {
            expr_safe(flat, caller, f, count, visiting) && expr_safe(flat, caller, f, e, visiting)
        }
        Expr::Sel { e, msb, lsb } => {
            expr_safe(flat, caller, f, e, visiting)
                && expr_safe(flat, caller, f, msb, visiting)
                && expr_safe(flat, caller, f, lsb, visiting)
        }
        Expr::Idx { e, i } => {
            expr_safe(flat, caller, f, e, visiting) && expr_safe(flat, caller, f, i, visiting)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn call_safe(
    flat: &Flat,
    caller: usize,
    f: &FlatFunc,
    name: &str,
    args: &[Expr],
    shapes: &[ShapeBind],
    visiting: &mut BTreeSet<usize>,
) -> bool {
    if expr::is_random_call(name, args) || expr::is_urandom_range_call(name, args) {
        return false;
    }
    let arg_real = |arg: &Expr| funcall::real::expr_is_real(Some((flat, caller)), f, arg);
    let operands_safe = |visiting: &mut BTreeSet<usize>| {
        args.iter()
            .all(|arg| expr_safe(flat, caller, f, arg, visiting))
            && shapes.iter().all(|shape| {
                expr_safe(flat, caller, f, &shape.lo, visiting)
                    && expr_safe(flat, caller, f, &shape.asc, visiting)
            })
    };
    if expr::is_current_time_call(name, args)
        || expr::is_clog2_call(name, args)
        || real::mathreal_op(name, args.len()).is_some()
        || kernel_pure_builtin(name)
    {
        return operands_safe(visiting);
    }
    if !operands_safe(visiting) {
        return false;
    }
    funcall::lookup::resolve_callee(flat, name, args, &arg_real, caller)
        .is_some_and(|callee| function_safe(flat, callee, visiting))
}

fn kernel_pure_builtin(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == FUNC_CONST_IDX
        || lower == FUNC_ARRAY_SIZE
        || lower == FUNC_REAL_IMAGE
        || lower == FUNC_PHYS_IMAGE
}
