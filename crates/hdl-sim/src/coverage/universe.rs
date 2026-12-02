//! The coverage universe: a static IR walk collecting every statement
//! span (line universe) and every branch-arm span (if then/else, case
//! items, case default). Split from `coverage.rs`.

use hdl_ir::{Design, Stmt};
use hdl_syntax::source::Span;
use std::collections::HashSet;

/// Walk the IR: all statement spans (line universe) and all branch-arm spans
/// (if then/else, case items, case default).
pub fn coverage_universe(design: &Design) -> (HashSet<Span>, HashSet<Span>) {
    let mut lines = HashSet::new();
    let mut branches = HashSet::new();
    for m in &design.modules {
        for p in &m.processes {
            walk(&p.body, &mut lines, &mut branches);
        }
        for f in &m.functions {
            walk(&f.body, &mut lines, &mut branches);
        }
    }
    (lines, branches)
}

/// The statement whose `Spanned` span identifies a branch arm.
fn arm_span(s: &Stmt) -> Option<Span> {
    match s {
        Stmt::Spanned { span, .. } => Some(*span),
        _ => None,
    }
}

fn walk(s: &Stmt, lines: &mut HashSet<Span>, branches: &mut HashSet<Span>) {
    match s {
        Stmt::Spanned { span, inner } => {
            lines.insert(*span);
            walk(inner, lines, branches);
        }
        Stmt::Return(_) => {}
        Stmt::Block(ss) => {
            for s in ss {
                walk(s, lines, branches);
            }
        }
        Stmt::If { then, els, .. } => {
            if let Some(sp) = arm_span(then) {
                branches.insert(sp);
            }
            if let Some(e) = els {
                if let Some(sp) = arm_span(e) {
                    branches.insert(sp);
                }
            }
            walk(then, lines, branches);
            if let Some(e) = els {
                walk(e, lines, branches);
            }
        }
        Stmt::Case { items, default, .. } => walk_case(items, default.as_deref(), lines, branches),
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => walk(stmt, lines, branches),
        // `wait until` has no nested statement to cover.
        Stmt::WaitUntil { .. } => {}
        Stmt::For {
            init, step, body, ..
        } => {
            walk(init, lines, branches);
            walk(step, lines, branches);
            walk(body, lines, branches);
        }
        Stmt::Repeat { body, .. } => walk(body, lines, branches),
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
        Stmt::Assign { .. }
        | Stmt::ProcContAssign { .. }
        | Stmt::Deassign { .. }
        | Stmt::AssignDelayed { .. }
        | Stmt::ExprStmt(_)
        | Stmt::Null
        | Stmt::SysCall { .. } => {}
    }
}

/// Case items and the case default are branch arms too: each contributes
/// its arm span (if any) and its nested walk.
fn walk_case(
    items: &[(Vec<hdl_ir::Expr>, Stmt)],
    default: Option<&Stmt>,
    lines: &mut HashSet<Span>,
    branches: &mut HashSet<Span>,
) {
    for (_, item) in items {
        if let Some(sp) = arm_span(item) {
            branches.insert(sp);
        }
        walk(item, lines, branches);
    }
    if let Some(d) = default {
        if let Some(sp) = arm_span(d) {
            branches.insert(sp);
        }
        walk(d, lines, branches);
    }
}
