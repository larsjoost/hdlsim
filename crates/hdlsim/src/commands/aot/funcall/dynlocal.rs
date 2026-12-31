//! Dynamic-width function locals: AOT resolution against declared
//! defaults.
//!
//! `FuncIr::dyn_locals` records locals whose declared width references
//! subprogram formals (`variable v : std_ulogic_vector(W-1 downto 0)`
//! with `CONSTANT W : positive := 8`); the interpreter re-folds the
//! width per call. The AOT frame is static — the registration width is
//! a 1-bit fallback — so such functions are outside the subset as-is.
//!
//! A function is still compilable when every width expression folds
//! against the formals' *declared defaults* AND every call site in the
//! design binds the referenced formals with the default value (or an
//! equal literal): the per-call fold then always yields the same width,
//! and a static slot at that width is exact for every admitted call.
//! [`resolve_dyn_locals`] performs that proof once per pass and returns
//! an owned `Flat` with the folded widths baked into `slots` and the
//! `dyn_locals` records cleared — downstream (check + codegen) sees a
//! plain static function. When any call site binds a different value,
//! no rewrite happens and the check rejects the function as before;
//! the fallback interpreter re-folds per call on the original `Flat`,
//! which this pass never touches.

use std::collections::BTreeSet;

use super::lookup;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{BinOp, Expr, SigId, Stmt};

/// Fold a recorded width expression under the formals' declared
/// defaults. Only formal references with known literal defaults and the
/// constant arithmetic the width syntax produces (Add/Sub/Mul over
/// literals, transparent `Signed` marks) participate; anything else
/// fails the fold and the function stays dynamic.
fn fold_width(expr: &Expr, f: &FlatFunc) -> Option<i64> {
    match expr {
        Expr::Lit(v) if v.is_known() && v.width() <= 64 => Some(v.to_u64()? as i64),
        Expr::Sig(slot) => {
            let formal = (*slot as usize).checked_sub(1)?;
            let value = f.defaults.get(formal)?.as_ref()?;
            if value.real || !value.is_known() || value.width() > 64 {
                return None;
            }
            Some(value.to_u64()? as i64)
        }
        // A signedness marker is transparent in both backends (#1065).
        Expr::Signed(e) => fold_width(e, f),
        Expr::Bin { op, l, r } => {
            let (a, b) = (fold_width(l, f)?, fold_width(r, f)?);
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                _ => None,
            }
        }
        // The `max`/`min` builtins over foldable operands: both args
        // must fold (a user callee or any other shape stays rejected).
        // Soundness rides the same guard as the rest of the fold: any
        // formal referenced inside is a width-referencing formal, so
        // every call site must bind it default-or-equal before the
        // rewrite is applied.
        Expr::Call { name, args, .. } if (name == "max" || name == "min") && args.len() == 2 => {
            let (a, b) = (fold_width(&args[0], f)?, fold_width(&args[1], f)?);
            Some(if name == "max" { a.max(b) } else { a.min(b) })
        }
        _ => None,
    }
}

/// Collect the formal indices a width expression reads (a frame slot id
/// `s` is formal `s - 1`). Full-tree walk: the recorded width expr nests
/// (`(Sig(1) - 1 - 0) + 1) * elem_w`), so direct-children visits miss
/// the formal references.
pub(super) fn formal_refs(expr: &Expr, out: &mut BTreeSet<usize>) {
    match expr {
        Expr::Sig(slot) => {
            if *slot >= 1 {
                out.insert(*slot as usize - 1);
            }
        }
        _ => sub_exprs(expr, &mut |e| formal_refs(e, out)),
    }
}

/// One observed call site: the resolved callee and, per formal position
/// of interest, the actual's literal value (`None` = not a literal).
pub(super) type Site = (usize, Vec<(usize, Option<u64>)>);

/// A known literal value, for the default-equality test.
fn lit_value(arg: &Expr) -> Option<u64> {
    match arg {
        Expr::Lit(v) if v.is_known() && v.width() <= 64 => v.to_u64(),
        _ => None,
    }
}

/// Resolution-only callee lookup (no capability walk — the enforcement
/// here must not memoize supported-results for a `Flat` the check will
/// not see). `caller` selects the frame-aware resolver used for calls
/// inside function bodies.
fn resolve_call(flat: &Flat, name: &str, args: &[Expr], caller: Option<usize>) -> Option<usize> {
    let arg_real = |arg: &Expr| super::super::real::expr_is_real(flat, arg);
    match caller {
        Some(caller) => lookup::resolve_callee(flat, name, args, &arg_real, caller),
        None => lookup::resolve_call(flat, name, args, &arg_real),
    }
}

/// Whether one call site is width-invariant for `callee`: every
/// width-referencing formal is omitted (the default binds) or bound
/// with a literal equal to the default.
fn call_width_invariant(
    f: &FlatFunc,
    refs: &BTreeSet<usize>,
    actuals: &[(usize, Option<u64>)],
) -> bool {
    refs.iter().all(|&j| {
        let actual = actuals
            .iter()
            .find(|(pos, _)| *pos == j)
            .map(|(_, value)| *value);
        let default = f
            .defaults
            .get(j)
            .and_then(|d| d.as_ref())
            .and_then(|d| d.to_u64());
        actual_matches_default(actual, default)
    })
}

fn actual_matches_default(actual: Option<Option<u64>>, default: Option<u64>) -> bool {
    match actual {
        None => default.is_some(),
        Some(None) => false,
        Some(Some(value)) => default == Some(value),
    }
}

/// Visit an expression node's subnodes (shape binds excluded: they are
/// call-level capability questions, and an observable-formal call is
/// rejected as a whole).
fn sub_exprs(e: &Expr, f: &mut impl FnMut(&Expr)) {
    match e {
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => f(e),
        Expr::Bin { l, r, .. } => {
            f(l);
            f(r);
        }
        Expr::Cond { c, t, e } => {
            f(c);
            f(t);
            f(e);
        }
        Expr::Call { args, .. } => args.iter().for_each(f),
        Expr::Concat(parts) => parts.iter().for_each(f),
        Expr::Replicate { count, e } => {
            f(count);
            f(e);
        }
        Expr::Sel { e, msb, lsb } => {
            f(e);
            f(msb);
            f(lsb);
        }
        Expr::Idx { e, i } => {
            f(e);
            f(i);
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => {}
    }
}

/// Collect the width-sensitive call sites under one expression node.
fn collect_sites_expr(
    e: &Expr,
    flat: &Flat,
    refs: &[(usize, BTreeSet<usize>)],
    caller: Option<usize>,
    out: &mut Vec<Site>,
) {
    if let Expr::Call { name, args, .. } = e {
        if let Some(idx) = resolve_call(flat, name, args, caller) {
            if refs.iter().any(|(i, _)| *i == idx) {
                out.push((
                    idx,
                    args.iter()
                        .enumerate()
                        .map(|(j, a)| (j, lit_value(a)))
                        .collect(),
                ));
            }
        }
    }
    sub_exprs(e, &mut |sub| {
        collect_sites_expr(sub, flat, refs, caller, out)
    });
}

/// Collect the width-sensitive call sites under one statement tree.
fn collect_sites_stmt(
    stmt: &Stmt,
    flat: &Flat,
    refs: &[(usize, BTreeSet<usize>)],
    caller: Option<usize>,
    out: &mut Vec<Site>,
) {
    match stmt {
        Stmt::Spanned { inner, .. } => collect_sites_stmt(inner, flat, refs, caller, out),
        Stmt::Block(stmts) => stmts
            .iter()
            .for_each(|s| collect_sites_stmt(s, flat, refs, caller, out)),
        Stmt::If { .. }
        | Stmt::Case { .. }
        | Stmt::AssignDelayed { .. }
        | Stmt::WaitUntil { .. }
        | Stmt::For { .. }
        | Stmt::Repeat { .. } => collect_sites_compound(stmt, flat, refs, caller, out),
        Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
            collect_sites_expr(lhs, flat, refs, caller, out);
            collect_sites_expr(rhs, flat, refs, caller, out);
        }
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => {
            collect_sites_stmt(stmt, flat, refs, caller, out)
        }
        Stmt::SysCall { args, .. } => args
            .iter()
            .for_each(|a| collect_sites_expr(a, flat, refs, caller, out)),
        Stmt::ExprStmt(e) => collect_sites_expr(e, flat, refs, caller, out),
        Stmt::Return(e) => collect_sites_expr(e, flat, refs, caller, out),
        Stmt::Deassign { lhs } => collect_sites_expr(lhs, flat, refs, caller, out),
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Null => {}
    }
}

/// The selector expression and every choice/body of a case statement.
fn collect_sites_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    flat: &Flat,
    refs: &[(usize, BTreeSet<usize>)],
    caller: Option<usize>,
    out: &mut Vec<Site>,
) {
    collect_sites_expr(expr, flat, refs, caller, out);
    for (choices, body) in items {
        choices
            .iter()
            .for_each(|c| collect_sites_expr(c, flat, refs, caller, out));
        collect_sites_stmt(body, flat, refs, caller, out);
    }
}

/// The multi-child statement arms of `collect_sites_stmt` (control
/// flow, delayed assigns, wait conditions): every child expression and
/// nested statement is visited.
fn collect_sites_compound(
    stmt: &Stmt,
    flat: &Flat,
    refs: &[(usize, BTreeSet<usize>)],
    caller: Option<usize>,
    out: &mut Vec<Site>,
) {
    match stmt {
        Stmt::If { cond, then, els } => {
            collect_sites_expr(cond, flat, refs, caller, out);
            collect_sites_stmt(then, flat, refs, caller, out);
            els.iter()
                .for_each(|s| collect_sites_stmt(s, flat, refs, caller, out));
        }
        Stmt::Case { expr, items, .. } => {
            collect_sites_case(expr, items, flat, refs, caller, out);
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => {
            collect_sites_expr(lhs, flat, refs, caller, out);
            collect_sites_expr(rhs, flat, refs, caller, out);
            collect_sites_expr(delay, flat, refs, caller, out);
        }
        Stmt::WaitUntil { cond, timeout, .. } => {
            cond.iter()
                .for_each(|e| collect_sites_expr(e, flat, refs, caller, out));
            timeout
                .iter()
                .for_each(|e| collect_sites_expr(e, flat, refs, caller, out));
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            collect_sites_stmt(init, flat, refs, caller, out);
            collect_sites_expr(cond, flat, refs, caller, out);
            collect_sites_stmt(step, flat, refs, caller, out);
            collect_sites_stmt(body, flat, refs, caller, out);
        }
        Stmt::Repeat { count, body } => {
            collect_sites_expr(count, flat, refs, caller, out);
            collect_sites_stmt(body, flat, refs, caller, out);
        }
        _ => {}
    }
}

/// Collect every call site for the referenced functions, including calls
/// inside function bodies with frame-aware callee resolution.
pub(super) fn width_sites(flat: &Flat, refs: &[(usize, BTreeSet<usize>)]) -> Vec<Site> {
    let mut sites: Vec<Site> = Vec::new();
    for assign in &flat.assigns {
        collect_sites_expr(&assign.lhs, flat, refs, None, &mut sites);
        collect_sites_expr(&assign.rhs, flat, refs, None, &mut sites);
    }
    for proc in &flat.procs {
        collect_sites_stmt(&proc.body, flat, refs, None, &mut sites);
    }
    for (idx, func) in flat.functions.iter().enumerate() {
        collect_sites_stmt(&func.body, flat, refs, Some(idx), &mut sites);
    }
    sites
}

/// Whether every call site in the design binds each width-referencing
/// formal default-or-equal: process assigns, process bodies, and
/// function bodies (frame-aware callee resolution per context).
fn sites_bind_width_formals(flat: &Flat, refs: &[(usize, BTreeSet<usize>)]) -> bool {
    width_sites(flat, refs).iter().all(|(idx, actuals)| {
        let Some((_, set)) = refs.iter().find(|(i, _)| i == idx) else {
            return true;
        };
        call_width_invariant(&flat.functions[*idx], set, actuals)
    })
}

/// Resolve every foldable dynamic-width function local and return an
/// owned `Flat` with the folded widths baked in and the records
/// cleared. `None` = nothing to rewrite (no dynamic locals), the fold
/// failed, or some call site binds a width-referencing formal with a
/// non-default value — the caller keeps the original `Flat`.
pub(in super::super) fn resolve_dyn_locals(flat: &Flat) -> Option<Flat> {
    if flat.functions.iter().all(|f| f.dyn_locals.is_empty()) {
        return None;
    }
    // Per callee: (slot id, folded width) rewrites and the union of
    // width-referencing formals.
    let mut rewrites: Vec<(usize, Vec<(SigId, usize)>)> = Vec::new();
    let mut refs: Vec<(usize, BTreeSet<usize>)> = Vec::new();
    for (idx, f) in flat.functions.iter().enumerate() {
        if f.dyn_locals.is_empty() {
            continue;
        }
        let mut widths = Vec::new();
        let mut set = BTreeSet::new();
        // A fold failure leaves THIS function dynamic ('length-dependent
        // widths have no default to fold through) instead of cancelling
        // the rewrite for every foldable function: the sites guard and
        // the rewrite are per-callee, and the capability check falls
        // back per function (#1050).
        let mut foldable = true;
        for (sig, expr) in &f.dyn_locals {
            let Some(width) = fold_width(expr, f) else {
                foldable = false;
                break;
            };
            if !(1..=128).contains(&width) {
                foldable = false;
                break;
            }
            formal_refs(expr, &mut set);
            widths.push((*sig, width as usize));
        }
        if foldable {
            rewrites.push((idx, widths));
            refs.push((idx, set));
        }
    }
    if rewrites.is_empty() {
        return None;
    }
    // Every call site in the design must bind the width-referencing
    // formals default-or-equal: process assigns, process bodies, and
    // function bodies (frame-aware callee resolution per context).
    if !sites_bind_width_formals(flat, &refs) {
        return None;
    }
    let mut rewritten = flat.clone();
    for (idx, widths) in rewrites {
        let f = &mut rewritten.functions[idx];
        for (slot, width) in widths {
            f.slots[slot as usize] = width;
        }
        f.dyn_locals.clear();
    }
    Some(rewritten)
}

#[cfg(test)]
mod tests {
    use super::actual_matches_default;

    #[test]
    fn nonliteral_actual_is_not_an_omitted_default() {
        assert!(actual_matches_default(None, Some(8)));
        assert!(!actual_matches_default(None, None));
        assert!(!actual_matches_default(Some(None), Some(8)));
        assert!(actual_matches_default(Some(Some(8)), Some(8)));
        assert!(!actual_matches_default(Some(Some(4)), Some(8)));
    }
}
