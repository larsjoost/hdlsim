//! Exact low-bit rewriting for wide concatenations raised to exponent one.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, Stmt};

fn suffix(parts: &[Expr], widths: &[usize], target_width: usize) -> Option<Expr> {
    if target_width == 0 || target_width > 128 {
        return None;
    }
    let mut remaining = target_width;
    let mut selected = Vec::new();
    for (part, &width) in parts.iter().zip(widths).rev() {
        if width == 0 || width > remaining {
            return None;
        }
        selected.push(part.clone());
        remaining -= width;
        if remaining == 0 {
            selected.reverse();
            return Some(if selected.len() == 1 {
                selected.pop()?
            } else {
                Expr::Concat(selected)
            });
        }
    }
    None
}

fn replacement(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Option<Expr> {
    let Expr::Sig(sid) = lhs else {
        return None;
    };
    let signal = flat.signals.get(*sid as usize)?;
    if signal.mem.is_some() {
        return None;
    }
    let target_width = signal.width;
    let Expr::Bin {
        op: BinOp::Pow,
        l,
        r,
    } = rhs
    else {
        return None;
    };
    if super::expr::const_eval(r) != Some(1) || super::expr::expr_width(flat, l) <= 128 {
        return None;
    }
    let Expr::Concat(parts) = l.as_ref() else {
        return None;
    };
    let widths: Vec<usize> = parts
        .iter()
        .map(|part| super::expr::expr_width(flat, part))
        .collect();
    suffix(parts, &widths, target_width)
}

fn rewrite_compound(flat: &Flat, stmt: &mut Stmt) -> bool {
    match stmt {
        Stmt::If { then, els, .. } => {
            let changed = rewrite_stmt(flat, then);
            let else_changed = els.as_deref_mut().is_some_and(|e| rewrite_stmt(flat, e));
            changed || else_changed
        }
        Stmt::Case { items, default, .. } => {
            let mut changed = false;
            for (_, body) in items {
                changed |= rewrite_stmt(flat, body);
            }
            changed |= default
                .as_deref_mut()
                .is_some_and(|body| rewrite_stmt(flat, body));
            changed
        }
        Stmt::For {
            init, step, body, ..
        } => {
            let init_changed = rewrite_stmt(flat, init);
            let step_changed = rewrite_stmt(flat, step);
            let body_changed = rewrite_stmt(flat, body);
            init_changed || step_changed || body_changed
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => rewrite_stmt(flat, stmt),
        _ => false,
    }
}

fn rewrite_stmt(flat: &Flat, stmt: &mut Stmt) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => rewrite_stmt(flat, inner),
        Stmt::Block(stmts) => {
            let mut changed = false;
            for stmt in stmts {
                changed |= rewrite_stmt(flat, stmt);
            }
            changed
        }
        Stmt::Assign { lhs, rhs, .. } => {
            if let Some(expr) = replacement(flat, lhs, rhs) {
                *rhs = expr;
                true
            } else {
                false
            }
        }
        _ => rewrite_compound(flat, stmt),
    }
}

/// Rewrite aligned wide exponent-one assignments to their exact low bits.
pub(super) fn resolve(flat: &Flat) -> Option<Flat> {
    let mut rewritten = flat.clone();
    let mut changed = false;
    for proc in &mut rewritten.procs {
        changed |= rewrite_stmt(flat, &mut proc.body);
    }
    for assign in &mut rewritten.assigns {
        if let Some(expr) = replacement(flat, &assign.lhs, &assign.rhs) {
            assign.rhs = expr;
            changed = true;
        }
    }
    changed.then_some(rewritten)
}

#[cfg(test)]
mod tests {
    use super::suffix;
    use hdl_ir::{Expr, Value};

    fn lit(width: usize) -> Expr {
        Expr::Lit(Value::from_u64(width, 0))
    }

    #[test]
    fn selects_only_aligned_low_concat_parts() {
        let parts = vec![lit(65), lit(65)];
        assert!(matches!(
            suffix(&parts, &[65, 65], 65),
            Some(Expr::Lit(value)) if value.width() == 65
        ));
        assert!(suffix(&parts, &[65, 65], 64).is_none());
        assert!(suffix(&parts, &[65, 65], 130).is_none());
        let parts = vec![lit(64), lit(32), lit(32)];
        assert!(matches!(
            suffix(&parts, &[64, 32, 32], 64),
            Some(Expr::Concat(selected))
                if selected.len() == 2
                    && selected.iter().all(|part| matches!(
                        part,
                        Expr::Lit(value) if value.width() == 32
                    ))
        ));
    }
}
