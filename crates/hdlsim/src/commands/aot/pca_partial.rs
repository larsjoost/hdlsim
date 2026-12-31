//! Driver helpers shared by PCA capability checks.

use hdl_ir::{Expr, SigId, Stmt};

pub(super) fn drives(lhs: &Expr, sid: SigId) -> bool {
    let mut driven = Vec::new();
    lhs.collect_driven(&mut driven);
    driven.contains(&sid)
}

pub(super) fn partial_drive(stmt: &Stmt, sid: SigId) -> bool {
    match stmt {
        Stmt::Assign { lhs, .. } | Stmt::AssignDelayed { lhs, .. } => {
            drives(lhs, sid) && !matches!(lhs, Expr::Sig(s) if *s == sid)
        }
        Stmt::Spanned { inner, .. } => partial_drive(inner, sid),
        Stmt::Block(stmts) => stmts.iter().any(|stmt| partial_drive(stmt, sid)),
        Stmt::If { then, els, .. } => {
            partial_drive(then, sid) || els.as_deref().is_some_and(|stmt| partial_drive(stmt, sid))
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| partial_drive(body, sid))
                || default
                    .as_deref()
                    .is_some_and(|stmt| partial_drive(stmt, sid))
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => partial_drive(stmt, sid),
        Stmt::For {
            init, step, body, ..
        } => partial_drive(init, sid) || partial_drive(step, sid) || partial_drive(body, sid),
        _ => false,
    }
}
