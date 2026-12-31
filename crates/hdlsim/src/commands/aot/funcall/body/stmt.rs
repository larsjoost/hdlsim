//! Statement-level definitely-written proof for function bodies.

use super::super::lookup::display_name;
use super::super::reject;
use super::expr_ok;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{Expr, Stmt};

type CaseParts<'a> = (&'a Expr, &'a [(Vec<Expr>, Stmt)], Option<&'a Stmt>);

/// Check a function body statement, tracking which slot bits have been
/// definitely written. Reads of unwritten bits are rejected (the
/// interpreter would produce X; AOT is 2-state and would produce 0).
pub(super) fn body_ok(
    flat: Option<(&Flat, usize)>,
    stmt: &Stmt,
    f: &FlatFunc,
    is_procedure: bool,
    written: &mut [u128],
) -> bool {
    match stmt {
        Stmt::Null => true,
        Stmt::Spanned { inner, span } => {
            // The inner walk notes the cause first (deepest wins); this
            // wrapper records the finest spanned statement on the failing
            // path so the WARN can carry a source location.
            let ok = body_ok(flat, inner, f, is_procedure, written);
            if !ok {
                reject::note_span(*span);
            }
            ok
        }
        Stmt::Block(stmts) => stmts
            .iter()
            .all(|s| body_ok(flat, s, f, is_procedure, written)),
        Stmt::If { cond, then, els } => {
            if_ok(flat, cond, then, els.as_deref(), f, is_procedure, written)
        }
        Stmt::Case { matching: true, .. } => false,
        Stmt::Case {
            expr,
            items,
            default,
            ..
        } => case_ok(
            flat,
            (expr, items, default.as_deref()),
            f,
            is_procedure,
            written,
        ),
        Stmt::Assign { lhs, rhs, nba } => {
            (!*nba || (!is_procedure && uplevel_lhs(f, lhs)))
                && assign_ok(flat, lhs, rhs, f, written)
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => for_ok(flat, (init, cond, step, body), f, is_procedure, written),
        Stmt::Return(e) => expr_ok(flat, e, f, written),
        Stmt::SysCall { .. } => syscall_stmt_ok(flat, stmt, f, written),
        other => unsupported(f, other),
    }
}

fn for_ok(
    flat: Option<(&Flat, usize)>,
    parts: (&Stmt, &Expr, &Stmt, &Stmt),
    f: &FlatFunc,
    is_procedure: bool,
    written: &mut [u128],
) -> bool {
    let (init, cond, step, body) = parts;
    body_ok(flat, init, f, is_procedure, written)
        && expr_ok(flat, cond, f, written)
        && body_ok(flat, step, f, is_procedure, written)
        && body_ok(flat, body, f, is_procedure, written)
}

fn syscall_stmt_ok(
    flat: Option<(&Flat, usize)>,
    stmt: &Stmt,
    f: &FlatFunc,
    written: &mut [u128],
) -> bool {
    match stmt {
        Stmt::SysCall { name, args, .. } if name == "assert" => {
            super::super::syscall_ok::assert_ok(flat, args, f, written)
        }
        Stmt::SysCall { name, args, .. } if name == "report" => {
            super::super::syscall_ok::report_ok(flat, args, f, written)
        }
        _ => false,
    }
}

fn unsupported(f: &FlatFunc, stmt: &Stmt) -> bool {
    reject::note_detail(
        display_name(&f.name),
        format!("unsupported statement ({})", stmt_kind(stmt)),
    );
    false
}

/// A short variant name for an unsupported statement, for the cause text.
fn stmt_kind(stmt: &Stmt) -> &'static str {
    match stmt {
        Stmt::Spanned { .. } => "spanned",
        Stmt::Block(_) => "block",
        Stmt::If { .. } => "if",
        Stmt::Case { .. } => "case",
        Stmt::Assign { .. } => "assign",
        Stmt::For { .. } => "for",
        Stmt::Return(_) => "return",
        Stmt::SysCall { .. } => "syscall",
        _ => "statement",
    }
}

fn assign_ok(
    flat: Option<(&Flat, usize)>,
    lhs: &Expr,
    rhs: &Expr,
    f: &FlatFunc,
    written: &mut [u128],
) -> bool {
    // Aggregate field writes are literal part-selects the write proof
    // (`partial_sel_ok`/`partial_idx_ok`) bounds-checks against the
    // target slot — the wide-slot prohibition is unnecessary for them.
    if !expr_ok(flat, rhs, f, written) {
        return false;
    }
    match lhs {
        Expr::Sig(slot) => {
            let slot = *slot as usize;
            if slot >= f.slots.len() {
                return false;
            }
            written[slot] = u128::MAX;
            true
        }
        Expr::Sel { e, msb, lsb } => {
            // The write's bound expressions are read before the write
            // lands (interpreter read-before-write), so prove them like
            // any other expression; `partial_sel_ok` then classifies the
            // write shape (literal / dynamic / runtime bounds).
            expr_ok(flat, msb, f, written)
                && expr_ok(flat, lsb, f, written)
                && super::super::write::partial_sel_ok(e, msb, lsb, f, written)
        }
        Expr::Idx { e, i } => super::super::write::partial_idx_ok(e, i, f, written),
        _ => false,
    }
}

fn uplevel_lhs(f: &FlatFunc, lhs: &Expr) -> bool {
    match lhs {
        Expr::Sig(sid) => f.uplevel.iter().any(|&(shadow, _)| shadow == *sid),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => uplevel_lhs(f, e),
        Expr::Concat(parts) => parts.iter().all(|part| uplevel_lhs(f, part)),
        _ => false,
    }
}

fn if_ok(
    flat: Option<(&Flat, usize)>,
    cond: &Expr,
    then: &Stmt,
    els: Option<&Stmt>,
    f: &FlatFunc,
    is_procedure: bool,
    written: &mut [u128],
) -> bool {
    if !expr_ok(flat, cond, f, written) {
        return false;
    }
    let mut then_written = written.to_vec();
    if !body_ok(flat, then, f, is_procedure, &mut then_written) {
        return false;
    }
    if let Some(e) = els {
        let mut els_written = written.to_vec();
        if !body_ok(flat, e, f, is_procedure, &mut els_written) {
            return false;
        }
        for (w, (t, el)) in written
            .iter_mut()
            .zip(then_written.iter().zip(els_written.iter()))
        {
            // Both paths must write a bit: intersection of masks.
            *w = *t & *el;
        }
    }
    true
}

fn case_ok(
    flat: Option<(&Flat, usize)>,
    parts: CaseParts<'_>,
    f: &FlatFunc,
    is_procedure: bool,
    written: &mut [u128],
) -> bool {
    let (expr, items, default) = parts;
    if !expr_ok(flat, expr, f, written) {
        return false;
    }
    let width = super::super::func_expr_width(expr, &f.slots, flat);
    if width == 0 || width > 64 || !case_choices_ok(items, width) {
        return false;
    }
    case_bodies_ok(flat, items, default, f, is_procedure, written)
}

fn case_choices_ok(items: &[(Vec<Expr>, Stmt)], width: usize) -> bool {
    items.iter().all(|(choices, _)| {
        !choices.is_empty()
            && choices.iter().all(|choice| {
                let Expr::Lit(value) = choice else {
                    return false;
                };
                value.is_known()
                    && !value.real
                    && value.width() <= 64
                    // The interpreter's case match resizes both sides to
                    // the max width and compares, so a choice matches iff
                    // its value equals the selector's — width equality is
                    // not required. Enum choices lower as 32-bit position
                    // literals against narrower slots.
                    && value
                        .to_u64()
                        .is_some_and(|val| width >= 64 || val < (1u64 << width))
            })
    })
}

fn case_bodies_ok(
    flat: Option<(&Flat, usize)>,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    f: &FlatFunc,
    is_procedure: bool,
    written: &mut [u128],
) -> bool {
    let mut merged = if default.is_some() {
        vec![u128::MAX; written.len()]
    } else {
        written.to_vec()
    };
    for (_, body) in items {
        if !merge_case_branch(flat, body, f, is_procedure, written, &mut merged) {
            return false;
        }
    }
    if let Some(body) = default {
        if !merge_case_branch(flat, body, f, is_procedure, written, &mut merged) {
            return false;
        }
    }
    written.clone_from_slice(&merged);
    true
}

fn merge_case_branch(
    flat: Option<(&Flat, usize)>,
    body: &Stmt,
    f: &FlatFunc,
    is_procedure: bool,
    written: &[u128],
    merged: &mut [u128],
) -> bool {
    let mut branch = written.to_vec();
    if !body_ok(flat, body, f, is_procedure, &mut branch) {
        return false;
    }
    for (merged, branch) in merged.iter_mut().zip(branch.iter()) {
        *merged &= *branch;
    }
    true
}
