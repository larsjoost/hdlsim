//! Known-data proofs for fixed-depth memory-file writes.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, Stmt, Value};

pub(super) fn check_flat(flat: &Flat) -> Result<(), String> {
    if crate::commands::run_options().aot_4state {
        return Ok(());
    }
    let drivers = flat
        .procs
        .iter()
        .map(|proc| {
            let mut driven = Vec::new();
            proc.body.collect_driven(&mut driven);
            driven
        })
        .collect::<Vec<_>>();
    check_ranges(flat, &drivers)?;
    super::memfile_data::check_flat(flat, &drivers)
}

fn check_ranges(flat: &Flat, drivers: &[Vec<SigId>]) -> Result<(), String> {
    check_range_forms(flat)?;
    for sid in range_targets(flat) {
        check_range_driver(flat, sid, drivers)?;
    }
    Ok(())
}

fn check_range_forms(flat: &Flat) -> Result<(), String> {
    for proc in &flat.procs {
        let mut result = Ok(());
        walk_stmt(&proc.body, &mut |stmt| {
            if result.is_err() {
                return;
            }
            let Stmt::SysCall { name, args, .. } = stmt else {
                return;
            };
            if is_writemem(name) && args.iter().skip(2).any(|arg| !supported_range_arg(arg)) {
                result = Err(range_error());
            }
        });
        result?;
    }
    Ok(())
}

pub(super) fn supported_range_arg(arg: &Expr) -> bool {
    match arg {
        Expr::Lit(value) => known_literal(value),
        Expr::Sig(_) => true,
        Expr::Signed(e) => supported_range_arg(e),
        Expr::Bin {
            op: BinOp::Add,
            l,
            r,
        } => supported_range_arg(l) && supported_range_arg(r),
        _ => false,
    }
}

fn range_targets(flat: &Flat) -> std::collections::BTreeSet<SigId> {
    let mut targets = std::collections::BTreeSet::new();
    for proc in &flat.procs {
        walk_stmt(&proc.body, &mut |stmt| {
            if let Stmt::SysCall { name, args, .. } = stmt {
                if is_writemem(name) {
                    for arg in args.iter().skip(2) {
                        let mut sids = Vec::new();
                        arg.collect_sigs(&mut sids);
                        targets.extend(sids);
                    }
                }
            }
        });
    }
    targets
}

fn check_range_driver(flat: &Flat, sid: SigId, drivers: &[Vec<SigId>]) -> Result<(), String> {
    let sig = &flat.signals[sid as usize];
    if matches!(sig.kind, hdl_ir::SigKind::Input | hdl_ir::SigKind::Inout)
        || sig.res_fn.is_some()
        || flat
            .assigns
            .iter()
            .any(|assign| drives_expr(&assign.lhs, sid))
    {
        return Err(range_error());
    }
    let pids = drivers
        .iter()
        .enumerate()
        .filter_map(|(pid, driven)| driven.contains(&sid).then_some(pid))
        .collect::<Vec<_>>();
    match pids.as_slice() {
        [] if initial_known_scalar(sig) => Ok(()),
        [pid] => {
            for (other, proc) in flat.procs.iter().enumerate() {
                if other != *pid && has_range_use(&proc.body, sid) {
                    return Err(range_error());
                }
            }
            let mut known = initial_known_scalar(sig);
            check_range_stmt(&flat.procs[*pid].body, sid, &mut known)
        }
        _ => Err(range_error()),
    }
}

fn initial_known_scalar(sig: &hdl_ir::elab::FlatSig) -> bool {
    sig.init.as_ref().is_some_and(known_literal)
}

fn check_range_stmt(stmt: &Stmt, sid: SigId, known: &mut bool) -> Result<(), String> {
    match stmt {
        Stmt::Spanned { inner, .. } => check_range_stmt(inner, sid, known),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                check_range_stmt(stmt, sid, known)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, nba } => check_range_assign(lhs, rhs, *nba, sid, known),
        Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => reject_range_write(lhs, sid),
        Stmt::If { .. } | Stmt::Case { .. } | Stmt::For { .. } | Stmt::Repeat { .. } => {
            check_range_control_flow(stmt, sid, *known)
        }
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => {
            check_range_stmt(stmt, sid, known)
        }
        Stmt::SysCall { name, args, .. } => check_range_syscall(name, args, sid, *known),
        _ => Ok(()),
    }
}

fn check_range_assign(
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
    sid: SigId,
    known: &mut bool,
) -> Result<(), String> {
    if !drives_expr(lhs, sid) {
        return Ok(());
    }
    if nba {
        return Err(range_error());
    }
    match (lhs, rhs) {
        (Expr::Sig(base), Expr::Lit(value)) if base == &sid && known_literal(value) => {
            *known = true;
            Ok(())
        }
        _ => Err(range_error()),
    }
}

fn check_range_control_flow(stmt: &Stmt, sid: SigId, known: bool) -> Result<(), String> {
    if drives_stmt(stmt, sid) {
        return Err(range_error());
    }
    let mut result = Ok(());
    walk_stmt(stmt, &mut |nested| {
        if result.is_ok() {
            if let Stmt::SysCall { name, args, .. } = nested {
                result = check_range_syscall(name, args, sid, known);
            }
        }
    });
    result
}

fn check_range_syscall(name: &str, args: &[Expr], sid: SigId, known: bool) -> Result<(), String> {
    if is_writemem(name) && range_use(args, sid) && !known {
        Err(range_error())
    } else {
        Ok(())
    }
}

fn reject_range_write(lhs: &Expr, sid: SigId) -> Result<(), String> {
    if drives_expr(lhs, sid) {
        Err(range_error())
    } else {
        Ok(())
    }
}

fn has_range_use(stmt: &Stmt, sid: SigId) -> bool {
    let mut found = false;
    walk_stmt(stmt, &mut |stmt| {
        if let Stmt::SysCall { name, args, .. } = stmt {
            found |= is_writemem(name) && range_use(args, sid);
        }
    });
    found
}

fn range_use(args: &[Expr], sid: SigId) -> bool {
    args.iter().skip(2).any(|arg| {
        let mut sids = Vec::new();
        arg.collect_sigs(&mut sids);
        sids.contains(&sid)
    })
}

fn range_error() -> String {
    "memory file task range".into()
}

fn known_literal(value: &Value) -> bool {
    !value.real && value.is_known()
}

fn drives_expr(expr: &Expr, sid: SigId) -> bool {
    let mut driven = Vec::new();
    expr.collect_driven(&mut driven);
    driven.contains(&sid)
}

fn drives_stmt(stmt: &Stmt, sid: SigId) -> bool {
    let mut driven = Vec::new();
    stmt.collect_driven(&mut driven);
    driven.contains(&sid)
}

fn is_writemem(name: &str) -> bool {
    matches!(name, "writememh" | "writememb")
}

fn walk_stmt<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Stmt)) {
    f(stmt);
    match stmt {
        Stmt::Spanned { inner, .. } => walk_stmt(inner, f),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                walk_stmt(stmt, f);
            }
        }
        Stmt::If { then, els, .. } => {
            walk_stmt(then, f);
            if let Some(stmt) = els {
                walk_stmt(stmt, f);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                walk_stmt(body, f);
            }
            if let Some(stmt) = default {
                walk_stmt(stmt, f);
            }
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => walk_stmt(stmt, f),
        Stmt::For {
            init, body, step, ..
        } => {
            walk_stmt(init, f);
            walk_stmt(body, f);
            walk_stmt(step, f);
        }
        _ => {}
    }
}
