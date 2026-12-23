//! Capability checks for exact constant procedural continuous assignments.

use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId, SigKind, Stmt};

pub(super) fn check_assign(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Result<(), String> {
    let sid = simple_target(flat, lhs)?;
    let Expr::Lit(value) = rhs else {
        return Err("procedural continuous assignment RHS".into());
    };
    if !value.is_known() {
        return Err("procedural continuous assignment RHS".into());
    }
    check_exclusive(flat, sid)
}

pub(super) fn check_deassign(flat: &Flat, lhs: &Expr) -> Result<(), String> {
    let sid = simple_target(flat, lhs)?;
    check_exclusive(flat, sid)
}

fn simple_target(flat: &Flat, lhs: &Expr) -> Result<SigId, String> {
    let Expr::Sig(sid) = lhs else {
        return Err("procedural continuous assignment target".into());
    };
    let signal = flat
        .signals
        .get(*sid as usize)
        .ok_or_else(|| "procedural continuous assignment target".to_string())?;
    if signal.mem.is_some()
        || signal.res_fn.is_some()
        || signal.kind == SigKind::Real
        || super::wide::is_wide(flat, *sid)
    {
        return Err("procedural continuous assignment target".into());
    }
    Ok(*sid)
}

fn check_exclusive(flat: &Flat, sid: SigId) -> Result<(), String> {
    let continuous = flat.assigns.iter().any(|assign| drives(&assign.lhs, sid));
    let procedural = flat.procs.iter().any(|proc| regular_drive(&proc.body, sid));
    if continuous || procedural {
        return Err("procedural continuous assignment target".into());
    }
    Ok(())
}

fn drives(lhs: &Expr, sid: SigId) -> bool {
    let mut driven = Vec::new();
    lhs.collect_driven(&mut driven);
    driven.contains(&sid)
}

fn regular_drive(stmt: &Stmt, sid: SigId) -> bool {
    match stmt {
        Stmt::Assign { lhs, .. } | Stmt::AssignDelayed { lhs, .. } => drives(lhs, sid),
        Stmt::Spanned { inner, .. } => regular_drive(inner, sid),
        Stmt::Block(stmts) => stmts.iter().any(|stmt| regular_drive(stmt, sid)),
        Stmt::If { then, els, .. } => {
            regular_drive(then, sid) || els.as_deref().is_some_and(|stmt| regular_drive(stmt, sid))
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| regular_drive(body, sid))
                || default
                    .as_deref()
                    .is_some_and(|stmt| regular_drive(stmt, sid))
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => regular_drive(stmt, sid),
        Stmt::For {
            init, step, body, ..
        } => regular_drive(init, sid) || regular_drive(step, sid) || regular_drive(body, sid),
        _ => false,
    }
}
