//! Semantics-preserving case normalization for the existing AOT lowering.
//!
//! Supported cases become priority if chains before process flattening.
//! Range operands are zero-extended or truncated to 64 bits before signed
//! comparison, matching the kernel's `to_i128_signed(64)` conversion.
//! Narrow metavalue choices on bare signals evaluate the selector and never
//! match known values because the kernel extends them with X. Others retain fallback.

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
    if let Some(rewritten) = rewrite_case_stmt(flat, s) {
        *s = rewritten;
        return true;
    }
    changed
}

fn rewrite_case_stmt(flat: &Flat, s: &Stmt) -> Option<Stmt> {
    let Stmt::Case {
        expr,
        items,
        default,
        matching,
    } = s
    else {
        return None;
    };
    let wildcard = if *matching {
        rewrite_wildcard(flat, expr, items, default)
    } else {
        None
    };
    wildcard.or_else(|| rewrite_ranges(flat, expr, items, default))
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

fn rewrite_ranges(
    flat: &Flat,
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: &Option<Box<Stmt>>,
) -> Option<Stmt> {
    if !items
        .iter()
        .any(|(conds, _)| conds.iter().any(|c| range_args(c).is_some()))
    {
        return None;
    }
    rewrite_case(items, default, |choice| {
        range_condition(expr, choice).or_else(|| plain_condition(flat, expr, choice))
    })
}

fn plain_condition(flat: &Flat, expr: &Expr, choice: &Expr) -> Option<Expr> {
    let Expr::Lit(value) = choice else {
        return None;
    };
    let four_state = crate::commands::run_options().aot_4state;
    if value.real || (!value.is_known() && !four_state) {
        return None;
    }
    let width = super::expr::expr_width(flat, expr)
        .max(value.width())
        .max(1);
    if width > 128 {
        return None;
    }
    let op = if four_state {
        BinOp::EqStrict
    } else {
        BinOp::Eq
    };
    Some(bin(op, resized(expr, width), resized(choice, width)))
}

fn range_args(e: &Expr) -> Option<&[Expr]> {
    let Expr::Call { name, args, .. } = e else {
        return None;
    };
    (name == hdl_ir::internal_names::FUNC_CASE_RANGE && args.len() == 3).then_some(args)
}

fn range_condition(expr: &Expr, choice: &Expr) -> Option<Expr> {
    let args = range_args(choice)?;
    let selector = signed64(expr);
    let lo = signed64(&args[0]);
    let hi = signed64(&args[1]);
    let ascending = bin(
        BinOp::LogAnd,
        bin(BinOp::Ge, selector.clone(), lo.clone()),
        bin(BinOp::Le, selector.clone(), hi.clone()),
    );
    let descending = bin(
        BinOp::LogAnd,
        bin(BinOp::Ge, selector.clone(), hi),
        bin(BinOp::Le, selector, lo),
    );
    Some(Expr::Cond {
        c: Box::new(args[2].clone()),
        t: Box::new(ascending),
        e: Box::new(descending),
    })
}

fn signed64(e: &Expr) -> Expr {
    Expr::Signed(Box::new(resized(e, 64)))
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

fn never_match(expr: &Expr) -> Expr {
    let zero = Expr::Lit(Value::from_u64(1, 0));
    Expr::Cond {
        c: Box::new(expr.clone()),
        t: Box::new(zero.clone()),
        e: Box::new(zero),
    }
}

/// The selector shapes a never-match condition is exact for: a known
/// literal, a signal, or a call whose arguments are all compile-time known.
fn known_selector(flat: &Flat, expr: &Expr) -> bool {
    matches!(expr, Expr::Sig(_) | Expr::Lit(_))
        || matches!(expr, Expr::Call { .. }) && super::fmt::known_call_free_arg(flat, expr)
}

/// The choice's literal value: a literal directly, or a constant expression
/// folded the way the kernel evaluates it. Non-constant choices return None
/// and keep the interpreter fallback — a dynamic value could carry X/Z bits
/// the two-state model cannot represent.
fn choice_value(flat: &Flat, choice: &Expr) -> Option<Value> {
    if let Expr::Lit(v) = choice {
        return Some(v.clone());
    }
    let value = super::const_abs::const_eval(choice)?;
    let width = super::expr::expr_width(flat, choice);
    if width == 0 || width > 128 {
        return None;
    }
    Some(Value::from_bits(
        (0..width)
            .map(|i| if (value >> i) & 1 != 0 { V1 } else { V0 })
            .collect(),
    ))
}

/// Per-bit value/care vectors for the wildcard compare. The flag marks a
/// non-'-' metavalue bit, which only matches the same selector metavalue.
fn care_bits(v: &Value, width: usize) -> (Vec<u8>, Vec<u8>, bool) {
    let mut value = Vec::with_capacity(width);
    let mut care = Vec::with_capacity(width);
    let mut solid_meta = false;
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
            _ => {
                solid_meta = true;
                value.push(V0);
                care.push(V0);
            }
        }
    }
    (value, care, solid_meta)
}

fn wildcard_condition(flat: &Flat, expr: &Expr, choice: &Expr) -> Option<Expr> {
    let Some(v) = choice_value(flat, choice) else {
        // Non-literal choice in a matching case: the lowerer passes
        // non-literal items through unchanged (no VDASH conversion), so
        // the kernel's matches_case compares with exact equality — VDASH
        // never appears. In 4-state mode, EqStrict compares both val and
        // x_mask, matching the kernel's raw-nibble equality. In 2-state
        // mode the choice could carry X/Z the model cannot represent.
        if !crate::commands::run_options().aot_4state {
            return None;
        }
        let width = super::expr::expr_width(flat, expr)
            .max(super::expr::expr_width(flat, choice))
            .max(1);
        if width > 128 {
            return None;
        }
        return Some(bin(
            BinOp::EqStrict,
            resized(expr, width),
            resized(choice, width),
        ));
    };
    if v.real {
        return None;
    }
    let selector_width = super::expr::expr_width(flat, expr).max(1);
    if selector_width > v.width() && v.has_meta() && !crate::commands::run_options().aot_4state {
        return known_selector(flat, expr).then(|| never_match(expr));
    }
    let width = selector_width.max(v.width());
    if width > 128 {
        return None;
    }
    let (value, care, solid_meta) = care_bits(&v, width);
    if solid_meta {
        // A non-'-' metavalue bit only matches the same metavalue in the
        // selector, which the two-state model never produces, so for a
        // provably known selector the choice can never match — exactly
        // like the kernel. Anything else keeps the fallback.
        return known_selector(flat, expr).then(|| never_match(expr));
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
        e: Box::new(expr.clone()),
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
