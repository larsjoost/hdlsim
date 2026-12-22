//! Build-time scan for `$delayed(sig, T)` calls, marking which signals
//! need value-history recording. Only signals actually read through
//! `'delayed` get a non-empty history Vec; `set_sig_force` gates the
//! recording on the inner Vec being non-empty, keeping the (overwhelmingly
//! common) no-`'delayed` design free of history overhead.
//!
//! Child module of `sim::build` so it can read the kernel's private
//! fields, the same pattern as `sim/depend/funcs.rs`.

use hdl_ir::{Edge, Expr, ShapeBind, Stmt};

/// Collect signals read through `$delayed(sig, T)` calls in an expression
/// tree, marking them in `needs`. The first argument of `$delayed` is the
/// signal expression; only a bare `Expr::Sig` root is tracked (a computed
/// signal expression reads `$delayed` as X at eval time anyway — see
/// `eval_delayed`).
pub(super) fn collect_delayed_sigs(e: &Expr, needs: &mut Vec<bool>) {
    match e {
        Expr::Call {
            name, args, shapes, ..
        } => {
            collect_delayed_call(name, args, shapes, needs);
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Hier(_) | Expr::Sig(_) => {}
        Expr::SigAttr { .. } => {}
        Expr::Bin { l, r, .. } => {
            collect_delayed_sigs(l, needs);
            collect_delayed_sigs(r, needs);
        }
        Expr::Un { e, .. } => collect_delayed_sigs(e, needs),
        Expr::Cond { c, t, e } => {
            collect_delayed_sigs(c, needs);
            collect_delayed_sigs(t, needs);
            collect_delayed_sigs(e, needs);
        }
        Expr::Stream { e, .. } => collect_delayed_sigs(e, needs),
        Expr::Concat(parts) => {
            for p in parts {
                collect_delayed_sigs(p, needs);
            }
        }
        Expr::Replicate { count, e } => {
            collect_delayed_sigs(count, needs);
            collect_delayed_sigs(e, needs);
        }
        Expr::Sel { e, msb, lsb } => {
            collect_delayed_sigs(e, needs);
            collect_delayed_sigs(msb, needs);
            collect_delayed_sigs(lsb, needs);
        }
        Expr::Idx { e, i } => {
            collect_delayed_sigs(e, needs);
            collect_delayed_sigs(i, needs);
        }
        Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => collect_delayed_sigs(e, needs),
    }
}

/// Handle the two `Expr::Call` arms: `$delayed` marks its first argument,
/// then both arms recurse into args and shape binds.
fn collect_delayed_call(name: &str, args: &[Expr], shapes: &[ShapeBind], needs: &mut Vec<bool>) {
    if name == hdl_ir::internal_names::FUNC_DELAYED {
        if let Some(Expr::Sig(s)) = args.first() {
            if (*s as usize) < needs.len() {
                needs[*s as usize] = true;
            }
        }
    }
    for a in args {
        collect_delayed_sigs(a, needs);
    }
    collect_delayed_shapes(shapes, needs);
}

/// Recurse into shape binds (lo, asc, and dimension expressions).
fn collect_delayed_shapes(shapes: &[ShapeBind], needs: &mut Vec<bool>) {
    for b in shapes {
        collect_delayed_sigs(&b.lo, needs);
        collect_delayed_sigs(&b.asc, needs);
        for (lo, n) in &b.dims {
            collect_delayed_sigs(lo, needs);
            collect_delayed_sigs(n, needs);
        }
    }
}

/// Walk a statement tree for `$delayed` calls in any expression position.
pub(super) fn collect_delayed_sigs_stmt(s: &Stmt, needs: &mut Vec<bool>) {
    match s {
        Stmt::Spanned { inner, .. } => collect_delayed_sigs_stmt(inner, needs),
        Stmt::Return(e) => collect_delayed_sigs(e, needs),
        Stmt::ExprStmt(e) => collect_delayed_sigs(e, needs),
        Stmt::Block(ss) => {
            for s in ss {
                collect_delayed_sigs_stmt(s, needs);
            }
        }
        Stmt::If { cond, then, els } => {
            collect_delayed_stmt_if(cond, then, els.as_deref(), needs);
        }
        Stmt::Case {
            expr,
            items,
            default,
            ..
        } => {
            collect_delayed_stmt_case(expr, items, default.as_deref(), needs);
        }
        Stmt::Assign { .. }
        | Stmt::ProcContAssign { .. }
        | Stmt::AssignDelayed { .. }
        | Stmt::Deassign { .. } => collect_delayed_stmt_assign(s, needs),
        Stmt::Delay { .. } | Stmt::Null | Stmt::Break { .. } | Stmt::Continue { .. } => {}
        Stmt::Wait { sens, body } => collect_delayed_stmt_wait(sens, body, needs),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            collect_delayed_stmt_wait_until(cond.as_ref(), sens, timeout.as_ref(), needs);
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            collect_delayed_stmt_for(init, cond, step, body, needs);
        }
        Stmt::Repeat { count, body } => {
            collect_delayed_sigs(count, needs);
            collect_delayed_sigs_stmt(body, needs);
        }
        Stmt::SysCall { args, shapes, .. } => {
            collect_delayed_stmt_syscall(args, shapes, needs);
        }
    }
}

/// Handle the assignment-family statements (`Assign`, `ProcContAssign`,
/// `AssignDelayed`, `Deassign`): collect from LHS, RHS, and delay exprs.
fn collect_delayed_stmt_assign(s: &Stmt, needs: &mut Vec<bool>) {
    match s {
        Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
            collect_delayed_sigs(lhs, needs);
            collect_delayed_sigs(rhs, needs);
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => {
            collect_delayed_sigs(lhs, needs);
            collect_delayed_sigs(rhs, needs);
            collect_delayed_sigs(delay, needs);
        }
        Stmt::Deassign { lhs } => collect_delayed_sigs(lhs, needs),
        _ => unreachable!("caller matches only assignment-family statements"),
    }
}

/// Handle `Stmt::If`: condition, then-branch, optional else-branch.
fn collect_delayed_stmt_if(cond: &Expr, then: &Stmt, els: Option<&Stmt>, needs: &mut Vec<bool>) {
    collect_delayed_sigs(cond, needs);
    collect_delayed_sigs_stmt(then, needs);
    if let Some(e) = els {
        collect_delayed_sigs_stmt(e, needs);
    }
}

/// Handle `Stmt::Wait`: sensitivity list, then body.
fn collect_delayed_stmt_wait(sens: &[Edge], body: &Stmt, needs: &mut Vec<bool>) {
    collect_delayed_sens(sens, needs);
    collect_delayed_sigs_stmt(body, needs);
}

/// Handle `Stmt::WaitUntil`: optional condition, sensitivity list, timeout.
fn collect_delayed_stmt_wait_until(
    cond: Option<&Expr>,
    sens: &[Edge],
    timeout: Option<&Expr>,
    needs: &mut Vec<bool>,
) {
    if let Some(c) = cond {
        collect_delayed_sigs(c, needs);
    }
    collect_delayed_sens(sens, needs);
    if let Some(t) = timeout {
        collect_delayed_sigs(t, needs);
    }
}

/// Handle `Stmt::For`: init statement, condition, step statement, body.
fn collect_delayed_stmt_for(
    init: &Stmt,
    cond: &Expr,
    step: &Stmt,
    body: &Stmt,
    needs: &mut Vec<bool>,
) {
    collect_delayed_sigs_stmt(init, needs);
    collect_delayed_sigs(cond, needs);
    collect_delayed_sigs_stmt(step, needs);
    collect_delayed_sigs_stmt(body, needs);
}

/// Handle `Stmt::SysCall`: arguments and shape binds.
fn collect_delayed_stmt_syscall(args: &[Expr], shapes: &[ShapeBind], needs: &mut Vec<bool>) {
    for a in args {
        collect_delayed_sigs(a, needs);
    }
    for b in shapes {
        collect_delayed_sigs(&b.lo, needs);
        collect_delayed_sigs(&b.asc, needs);
    }
}

/// Handle `Stmt::Case`: the selector expression, each item's condition
/// expressions and body, and the default body.
fn collect_delayed_stmt_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    needs: &mut Vec<bool>,
) {
    collect_delayed_sigs(expr, needs);
    for (conds, body) in items {
        for c in conds {
            collect_delayed_sigs(c, needs);
        }
        collect_delayed_sigs_stmt(body, needs);
    }
    if let Some(d) = default {
        collect_delayed_sigs_stmt(d, needs);
    }
}

/// Handle a sensitivity list: each entry's optional `iff` condition.
fn collect_delayed_sens(sens: &[Edge], needs: &mut Vec<bool>) {
    for e in sens {
        if let Some(iff) = &e.iff {
            collect_delayed_sigs(iff, needs);
        }
    }
}
