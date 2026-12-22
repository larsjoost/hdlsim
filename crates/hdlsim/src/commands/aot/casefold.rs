//! Semantics-preserving case normalization for the existing AOT lowering.
//!
//! Supported cases become priority if chains before process flattening.
//! Narrow metavalue choices are left for fallback because the kernel extends
//! them with X. Unsupported choices retain explicit fallback.

use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, V0, V1, VDASH};
use hdl_ir::{Expr, Stmt, Value};

pub(super) fn normalize_flat(flat: &mut Flat) -> bool {
    let replacements: Vec<(usize, Stmt)> = flat
        .procs
        .iter()
        .enumerate()
        .filter_map(|(pid, proc)| {
            let mut body = proc.body.clone();
            normalize_stmt(flat, &mut body).then_some((pid, body))
        })
        .collect();
    let changed = !replacements.is_empty();
    for (pid, body) in replacements {
        flat.procs[pid].body = body;
    }
    changed
}

fn normalize_stmt(flat: &Flat, s: &mut Stmt) -> bool {
    let mut changed = false;
    match s {
        Stmt::Spanned { inner, .. } => changed = normalize_stmt(flat, inner),
        Stmt::Block(ss) => {
            for s in ss {
                changed |= normalize_stmt(flat, s);
            }
        }
        Stmt::If { then, els, .. } => {
            changed |= normalize_stmt(flat, then);
            if let Some(e) = els {
                changed |= normalize_stmt(flat, e);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                changed |= normalize_stmt(flat, body);
            }
            if let Some(d) = default {
                changed |= normalize_stmt(flat, d);
            }
        }
        Stmt::Delay { stmt, .. } => changed = normalize_stmt(flat, stmt),
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => {
            changed = normalize_stmt(flat, body);
        }
        Stmt::For {
            init, step, body, ..
        } => {
            changed |= normalize_stmt(flat, init);
            changed |= normalize_stmt(flat, step);
            changed |= normalize_stmt(flat, body);
        }
        _ => {}
    }
    let replacement = match &*s {
        Stmt::Case {
            expr,
            items,
            default,
            matching: true,
        } => rewrite_wildcard(flat, expr, items, default),
        _ => None,
    };
    if let Some(rewritten) = replacement {
        *s = rewritten;
        return true;
    }
    changed
}

fn rewrite_wildcard(
    flat: &Flat,
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: &Option<Box<Stmt>>,
) -> Option<Stmt> {
    rewrite_case(items, default, |choice| {
        wildcard_condition(flat, expr, choice)
    })
}

fn rewrite_case(
    items: &[(Vec<Expr>, Stmt)],
    default: &Option<Box<Stmt>>,
    mut condition: impl FnMut(&Expr) -> Option<Expr>,
) -> Option<Stmt> {
    let mut otherwise = default.as_deref().cloned().unwrap_or(Stmt::Null);
    for (conds, body) in items.iter().rev() {
        let mut branch = otherwise;
        for choice in conds.iter().rev() {
            branch = Stmt::If {
                cond: condition(choice)?,
                then: Box::new(body.clone()),
                els: Some(Box::new(branch)),
            };
        }
        otherwise = branch;
    }
    Some(otherwise)
}

fn wildcard_condition(flat: &Flat, expr: &Expr, choice: &Expr) -> Option<Expr> {
    let Expr::Lit(v) = choice else {
        return None;
    };
    if v.real {
        return None;
    }
    let selector_width = super::expr::expr_width(flat, expr).max(1);
    if selector_width > v.width() && v.has_meta() {
        return None;
    }
    let width = selector_width.max(v.width());
    if width > 128 {
        return None;
    }
    let mut value = Vec::with_capacity(width);
    let mut care = Vec::with_capacity(width);
    for i in 0..width {
        let bit = if i < v.width() { v.bit(i) } else { V0 };
        match bit {
            VDASH => {
                value.push(V0);
                care.push(V0);
            }
            V0 | V1 => {
                value.push(bit);
                care.push(V1);
            }
            _ => return None,
        }
    }
    let xor = bin(
        BinOp::BXor,
        resized(expr, width),
        Expr::Lit(Value::from_bits(value)),
    );
    let masked = bin(BinOp::BAnd, xor, Expr::Lit(Value::from_bits(care)));
    Some(bin(BinOp::Eq, masked, Expr::Lit(Value::from_u64(1, 0))))
}

fn resized(expr: &Expr, width: usize) -> Expr {
    Expr::Resize {
        e: Box::new(Expr::Concat(vec![expr.clone()])),
        width,
        signed: false,
    }
}

fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::Bin {
        op,
        l: Box::new(l),
        r: Box::new(r),
    }
}
