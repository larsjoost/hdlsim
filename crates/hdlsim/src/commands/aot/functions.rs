//! Bottom-up folding of proven literal user-function calls during AOT
//! normalization, including calls inside function bodies.

use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::verilog_lower::const_eval_flat_function;
use hdl_ir::{Edge, Expr, ShapeBind, Stmt};

pub(super) fn normalize_flat(flat: &mut Flat) -> bool {
    let mut changed = false;
    for assign in &mut flat.assigns {
        changed |= fold_expr(&mut assign.rhs, &flat.functions);
    }
    for proc in &mut flat.procs {
        changed |= fold_stmt(&mut proc.body, &flat.functions);
    }
    for index in 0..flat.functions.len() {
        let mut body = flat.functions[index].body.as_ref().clone();
        if fold_stmt(&mut body, &flat.functions) {
            flat.functions[index].body = std::sync::Arc::new(body);
            changed = true;
        }
    }
    changed
}

fn fold_expr(expr: &mut Expr, functions: &[FlatFunc]) -> bool {
    let changed = match expr {
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => fold_expr(e, functions),
        Expr::Bin { l, r, .. } => fold_expr(l, functions) | fold_expr(r, functions),
        Expr::Cond { c, t, e } => {
            fold_expr(c, functions) | fold_expr(t, functions) | fold_expr(e, functions)
        }
        Expr::Call { args, shapes, .. } => {
            fold_exprs(args, functions) | fold_shapes(shapes, functions)
        }
        Expr::Concat(parts) => fold_exprs(parts, functions),
        Expr::Replicate { count, e } => fold_expr(count, functions) | fold_expr(e, functions),
        Expr::Sel { e, msb, lsb } => {
            fold_expr(e, functions) | fold_expr(msb, functions) | fold_expr(lsb, functions)
        }
        Expr::Idx { e, i } => fold_expr(e, functions) | fold_expr(i, functions),
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => false,
    };
    if matches!(expr, Expr::Call { .. }) {
        return fold_call(expr, functions) || changed;
    }
    changed
}

fn fold_call(expr: &mut Expr, functions: &[FlatFunc]) -> bool {
    let Expr::Call { name, args, shapes } = expr else {
        return false;
    };
    if !shapes.is_empty() {
        return false;
    }
    let Some(values) = literal_args(args) else {
        return false;
    };
    let mut candidates = functions
        .iter()
        .filter(|function| function.name == *name && function.arity == args.len());
    let Some(function) = candidates.next() else {
        return false;
    };
    if candidates.next().is_some() {
        return false;
    }
    let Some(value) = const_eval_flat_function(function, &values) else {
        return false;
    };
    *expr = Expr::Lit(value);
    true
}

fn literal_args(args: &[Expr]) -> Option<Vec<hdl_ir::Value>> {
    args.iter()
        .map(|arg| match arg {
            Expr::Lit(value) => Some(value.clone()),
            _ => None,
        })
        .collect()
}

fn fold_exprs(exprs: &mut [Expr], functions: &[FlatFunc]) -> bool {
    let mut changed = false;
    for expr in exprs {
        changed |= fold_expr(expr, functions);
    }
    changed
}

fn fold_shapes(shapes: &mut [ShapeBind], functions: &[FlatFunc]) -> bool {
    let mut changed = false;
    for shape in shapes {
        changed |= fold_expr(&mut shape.lo, functions);
        changed |= fold_expr(&mut shape.asc, functions);
        for (lo, size) in &mut shape.dims {
            changed |= fold_expr(lo, functions);
            changed |= fold_expr(size, functions);
        }
    }
    changed
}

fn fold_stmt(stmt: &mut Stmt, functions: &[FlatFunc]) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => fold_stmt(inner, functions),
        Stmt::Block(stmts) => fold_stmts(stmts, functions),
        Stmt::If { cond, then, els } => {
            fold_expr(cond, functions)
                | fold_stmt(then, functions)
                | fold_optional_stmt(els, functions)
        }
        Stmt::Case {
            expr,
            items,
            default,
            ..
        } => fold_case(expr, items, default, functions),
        Stmt::Assign { rhs, .. } | Stmt::ProcContAssign { rhs, .. } => fold_expr(rhs, functions),
        Stmt::AssignDelayed { rhs, delay, .. } => {
            fold_expr(rhs, functions) | fold_expr(delay, functions)
        }
        Stmt::Delay { stmt, .. } => fold_stmt(stmt, functions),
        Stmt::Wait { sens, body } => fold_edges(sens, functions) | fold_stmt(body, functions),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => fold_wait_until(cond, sens, timeout, functions),
        Stmt::SysCall { args, shapes, .. } => {
            fold_exprs(args, functions) | fold_shapes(shapes, functions)
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            fold_stmt(init, functions)
                | fold_expr(cond, functions)
                | fold_stmt(step, functions)
                | fold_stmt(body, functions)
        }
        Stmt::Repeat { count, body } => fold_expr(count, functions) | fold_stmt(body, functions),
        Stmt::ExprStmt(expr) => fold_expr(expr, functions),
        Stmt::Return(expr) => fold_expr(expr, functions),
        Stmt::Deassign { .. } | Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Null => false,
    }
}

fn fold_stmts(stmts: &mut [Stmt], functions: &[FlatFunc]) -> bool {
    let mut changed = false;
    for stmt in stmts {
        changed |= fold_stmt(stmt, functions);
    }
    changed
}

fn fold_optional_stmt(stmt: &mut Option<Box<Stmt>>, functions: &[FlatFunc]) -> bool {
    stmt.as_deref_mut()
        .is_some_and(|inner| fold_stmt(inner, functions))
}

fn fold_case(
    expr: &mut Expr,
    items: &mut [(Vec<Expr>, Stmt)],
    default: &mut Option<Box<Stmt>>,
    functions: &[FlatFunc],
) -> bool {
    let mut changed = fold_expr(expr, functions);
    for (choices, body) in items {
        changed |= fold_exprs(choices, functions);
        changed |= fold_stmt(body, functions);
    }
    changed | fold_optional_stmt(default, functions)
}

fn fold_edges(edges: &mut [Edge], functions: &[FlatFunc]) -> bool {
    let mut changed = false;
    for edge in edges {
        changed |= fold_optional_expr(&mut edge.iff, functions);
    }
    changed
}

fn fold_wait_until(
    cond: &mut Option<Expr>,
    sens: &mut [Edge],
    timeout: &mut Option<Expr>,
    functions: &[FlatFunc],
) -> bool {
    fold_optional_expr(cond, functions)
        | fold_edges(sens, functions)
        | fold_optional_expr(timeout, functions)
}

fn fold_optional_expr(expr: &mut Option<Expr>, functions: &[FlatFunc]) -> bool {
    expr.as_mut()
        .is_some_and(|inner| fold_expr(inner, functions))
}
