//! Static growth rewrite for a narrow dynamic-local function shape.
//!
//! Admission requires one dynamic local, one literal width at every call,
//! a leading known-bit replicate initialization, and only constant indexed
//! accesses afterward. The initialization becomes per-bit writes up to the
//! call width. Upper bits therefore stay unwritten in the body proof until
//! an explicit growth write, matching the interpreter's storage growth while
//! allowing a wider static AOT slot. All other shapes keep the fallback.

use super::dynlocal::{formal_refs, width_sites};
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{BinOp, Expr, ShapeBind, SigId, Stmt, Value};
use std::collections::BTreeSet;

#[derive(Default)]
struct Access {
    sigs: usize,
    bases: usize,
    max: u128,
    bad: bool,
}

/// Rewrite each admitted function independently; unadmitted functions keep
/// their dynamic records and the existing capability fallback.
pub(in super::super) fn resolve(flat: &Flat) -> Option<Flat> {
    let mut rewritten = flat.clone();
    let mut changed = false;
    for (index, function) in rewritten.functions.iter_mut().enumerate() {
        let Some((slot, width, body)) = resolve_function(flat, index) else {
            continue;
        };
        function.slots[slot as usize] = width;
        function.dyn_locals.clear();
        function.body = body.into();
        changed = true;
    }
    changed.then_some(rewritten)
}

fn resolve_function(flat: &Flat, index: usize) -> Option<(SigId, usize, Stmt)> {
    let function = flat.functions.get(index)?;
    let [(slot, width_expr)] = function.dyn_locals.as_slice() else {
        return None;
    };
    let mut refs = BTreeSet::new();
    formal_refs(width_expr, &mut refs);
    let sites = width_sites(flat, &[(index, refs)]);
    if sites.is_empty() {
        return None;
    }
    let mut initial = None;
    for (_, actuals) in &sites {
        let width = evaluated_width(width_expr, function, actuals)?;
        if initial.is_some_and(|old| old != width) {
            return None;
        }
        initial = Some(width);
    }
    let initial = initial?;
    let (count, element, rest) = split_initial(&function.body, *slot)?;
    for (_, actuals) in &sites {
        if evaluated_width(&count, function, actuals) != Some(initial) {
            return None;
        }
    }
    let width = initial.max(access_width(&rest, *slot)?);
    (width <= 128).then(|| (*slot, width, grow_body(*slot, initial, element, rest)))
}

fn evaluated_width(
    expr: &Expr,
    function: &FlatFunc,
    actuals: &[(usize, Option<u64>)],
) -> Option<usize> {
    let width = eval_width(expr, function, actuals)?;
    (1..=128).contains(&width).then_some(width as usize)
}

fn eval_width(expr: &Expr, function: &FlatFunc, actuals: &[(usize, Option<u64>)]) -> Option<i64> {
    match expr {
        Expr::Lit(value) => value_i64(value),
        Expr::Sig(slot) => {
            let formal = (*slot as usize).checked_sub(1)?;
            actual_value(function, formal, actuals)
        }
        Expr::Signed(inner) => eval_width(inner, function, actuals),
        Expr::Bin { op, l, r } => {
            let a = eval_width(l, function, actuals)?;
            let b = eval_width(r, function, actuals)?;
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div => a.checked_div(b),
                _ => None,
            }
        }
        Expr::Call { name, args, .. } if (name == "max" || name == "min") && args.len() == 2 => {
            let a = eval_width(&args[0], function, actuals)?;
            let b = eval_width(&args[1], function, actuals)?;
            Some(if name == "max" { a.max(b) } else { a.min(b) })
        }
        _ => None,
    }
}

fn actual_value(
    function: &FlatFunc,
    formal: usize,
    actuals: &[(usize, Option<u64>)],
) -> Option<i64> {
    match actuals.iter().find(|(position, _)| *position == formal) {
        Some((_, Some(value))) => i64::try_from(*value).ok(),
        Some((_, None)) => None,
        None => function.defaults.get(formal)?.as_ref().and_then(value_i64),
    }
}

fn value_i64(value: &Value) -> Option<i64> {
    if !value.is_known() || value.real || value.width() > 64 {
        return None;
    }
    i64::try_from(value.to_u64()?).ok()
}

fn split_initial(stmt: &Stmt, slot: SigId) -> Option<(Expr, Expr, Vec<Stmt>)> {
    let Stmt::Block(stmts) = stmt else {
        return None;
    };
    let (first, rest) = stmts.split_first()?;
    let Stmt::Assign {
        lhs: Expr::Sig(found),
        rhs: Expr::Replicate { count, e },
        nba: false,
    } = unwrap_span(first)
    else {
        return None;
    };
    if *found != slot {
        return None;
    }
    let Expr::Lit(value) = e.as_ref() else {
        return None;
    };
    if !value.is_known() || value.real || value.width() != 1 {
        return None;
    }
    Some(((**count).clone(), (**e).clone(), rest.to_vec()))
}

fn unwrap_span(mut stmt: &Stmt) -> &Stmt {
    while let Stmt::Spanned { inner, .. } = stmt {
        stmt = inner;
    }
    stmt
}

fn access_width(stmts: &[Stmt], slot: SigId) -> Option<usize> {
    let mut access = Access::default();
    for stmt in stmts {
        super::super::delayed::walk_stmt(stmt, &mut |stmt| {
            scan_stmt(stmt, slot, &mut access);
        });
    }
    if access.bad || access.sigs != access.bases {
        return None;
    }
    let width = usize::try_from(access.max.max(1)).ok()?;
    (width <= 128).then_some(width)
}

fn scan_stmt(stmt: &Stmt, slot: SigId, access: &mut Access) {
    if scan_write(stmt, slot, access) {
        return;
    }
    match stmt {
        Stmt::If { cond, .. } => scan_expr(cond, slot, access),
        Stmt::Case { expr, items, .. } => {
            scan_expr(expr, slot, access);
            for (choices, _) in items {
                for choice in choices {
                    scan_expr(choice, slot, access);
                }
            }
        }
        Stmt::Wait { sens, .. } => scan_edges(sens, slot, access),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            scan_edges(sens, slot, access);
            for expr in cond.iter().chain(timeout.iter()) {
                scan_expr(expr, slot, access);
            }
        }
        Stmt::SysCall { args, shapes, .. } => {
            for arg in args {
                scan_expr(arg, slot, access);
            }
            scan_shapes(shapes, slot, access);
        }
        Stmt::For { cond, .. } => scan_expr(cond, slot, access),
        Stmt::Repeat { count, .. } => scan_expr(count, slot, access),
        Stmt::ExprStmt(expr) => scan_expr(expr, slot, access),
        Stmt::Return(expr) => scan_expr(expr, slot, access),
        _ => {}
    }
}

fn scan_write(stmt: &Stmt, slot: SigId, access: &mut Access) -> bool {
    match stmt {
        Stmt::Assign { lhs, rhs, nba } => {
            let before = access.sigs;
            scan_expr(lhs, slot, access);
            if access.sigs != before && (*nba || super::super::expr::const_eval(rhs).is_none()) {
                access.bad = true;
            }
            scan_expr(rhs, slot, access);
            true
        }
        Stmt::AssignDelayed { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
            let before = access.sigs;
            scan_expr(lhs, slot, access);
            if access.sigs != before {
                access.bad = true;
            }
            scan_expr(rhs, slot, access);
            true
        }
        Stmt::Deassign { lhs } => {
            let before = access.sigs;
            scan_expr(lhs, slot, access);
            if access.sigs != before {
                access.bad = true;
            }
            true
        }
        _ => false,
    }
}

fn scan_edges(edges: &[hdl_ir::Edge], slot: SigId, access: &mut Access) {
    for edge in edges {
        if let Some(iff) = &edge.iff {
            scan_expr(iff, slot, access);
        }
    }
}

fn scan_shapes(shapes: &[ShapeBind], slot: SigId, access: &mut Access) {
    for shape in shapes {
        scan_expr(&shape.lo, slot, access);
        scan_expr(&shape.asc, slot, access);
        for (lo, count) in &shape.dims {
            scan_expr(lo, slot, access);
            scan_expr(count, slot, access);
        }
    }
}

fn scan_expr(expr: &Expr, slot: SigId, access: &mut Access) {
    match expr {
        Expr::Sig(found) if *found == slot => access.sigs += 1,
        Expr::SigAttr { sig, .. } if *sig == slot => access.bad = true,
        Expr::Idx { e, i } => scan_index(e, i, slot, access),
        Expr::Sel { e, msb, lsb } => scan_select(e, msb, lsb, slot, access),
        Expr::Rising(inner) | Expr::Falling(inner) | Expr::Prev(inner) => {
            let before = access.sigs;
            scan_expr(inner, slot, access);
            if access.sigs != before {
                access.bad = true;
            }
        }
        _ => scan_children(expr, slot, access),
    }
}

fn scan_index(e: &Expr, i: &Expr, slot: SigId, access: &mut Access) {
    if let Expr::Sig(base) = e {
        if *base == slot {
            access.sigs += 1;
            access.bases += 1;
            match super::super::expr::const_eval(i).and_then(|index| index.checked_add(1)) {
                Some(end) => access.max = access.max.max(end),
                None => access.bad = true,
            }
            scan_expr(i, slot, access);
            return;
        }
    }
    scan_nested_base(e, slot, access);
    scan_expr(i, slot, access);
}

fn scan_select(e: &Expr, msb: &Expr, lsb: &Expr, slot: SigId, access: &mut Access) {
    if let Expr::Sig(base) = e {
        if *base == slot {
            access.sigs += 1;
            access.bases += 1;
            match (
                super::super::expr::const_eval(msb),
                super::super::expr::const_eval(lsb),
            ) {
                (Some(msb), Some(lsb)) if msb >= lsb => {
                    if let Some(end) = msb.checked_add(1) {
                        access.max = access.max.max(end);
                    } else {
                        access.bad = true;
                    }
                }
                _ => access.bad = true,
            }
            scan_expr(msb, slot, access);
            scan_expr(lsb, slot, access);
            return;
        }
    }
    scan_nested_base(e, slot, access);
    scan_expr(msb, slot, access);
    scan_expr(lsb, slot, access);
}

fn scan_nested_base(e: &Expr, slot: SigId, access: &mut Access) {
    let before = access.sigs;
    scan_expr(e, slot, access);
    if access.sigs != before {
        access.bad = true;
    }
}

fn scan_children(expr: &Expr, slot: SigId, access: &mut Access) {
    match expr {
        Expr::Bin { l, r, .. } => {
            scan_expr(l, slot, access);
            scan_expr(r, slot, access);
        }
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => scan_expr(e, slot, access),
        Expr::Cond { c, t, e } => {
            scan_expr(c, slot, access);
            scan_expr(t, slot, access);
            scan_expr(e, slot, access);
        }
        Expr::Call { args, shapes, .. } => {
            for arg in args {
                scan_expr(arg, slot, access);
            }
            scan_shapes(shapes, slot, access);
        }
        Expr::Replicate { count, e } => {
            scan_expr(count, slot, access);
            scan_expr(e, slot, access);
        }
        _ => {}
    }
}

fn grow_body(slot: SigId, initial: usize, element: Expr, rest: Vec<Stmt>) -> Stmt {
    let mut stmts = Vec::with_capacity(initial + rest.len());
    for bit in 0..initial {
        stmts.push(Stmt::Assign {
            lhs: Expr::Idx {
                e: Box::new(Expr::Sig(slot)),
                i: Box::new(Expr::Lit(Value::from_u64(32, bit as u64))),
            },
            rhs: element.clone(),
            nba: false,
        });
    }
    stmts.extend(rest);
    Stmt::Block(stmts)
}
