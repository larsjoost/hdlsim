//! Known-data proofs for fixed-depth memory-file writes.

use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId, Stmt, Value};

pub(super) fn check_flat(flat: &Flat) -> Result<(), String> {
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
    for sid in memory_targets(flat) {
        check_memory_driver(flat, sid, &drivers)?;
    }
    Ok(())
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

fn supported_range_arg(arg: &Expr) -> bool {
    match arg {
        Expr::Lit(value) => known_literal(value),
        Expr::Sig(_) => true,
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
                        if let Expr::Sig(sid) = arg {
                            targets.insert(*sid);
                        }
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
    args.iter()
        .skip(2)
        .any(|arg| matches!(arg, Expr::Sig(other) if other == &sid))
}

fn range_error() -> String {
    "memory file task range".into()
}

fn memory_targets(flat: &Flat) -> std::collections::BTreeSet<SigId> {
    let mut targets = std::collections::BTreeSet::new();
    for proc in &flat.procs {
        walk_stmt(&proc.body, &mut |stmt| {
            if let Stmt::SysCall { name, args, .. } = stmt {
                if is_writemem(name) {
                    if let Some(sid) = call_memory(args) {
                        if super::const_mem::is_rw_mem(flat, sid) {
                            targets.insert(sid);
                        }
                    }
                }
            }
        });
    }
    targets
}

fn check_memory_driver(flat: &Flat, sid: SigId, drivers: &[Vec<SigId>]) -> Result<(), String> {
    let sig = &flat.signals[sid as usize];
    if matches!(sig.kind, hdl_ir::SigKind::Input | hdl_ir::SigKind::Inout)
        || sig.res_fn.is_some()
        || flat
            .assigns
            .iter()
            .any(|assign| drives_expr(&assign.lhs, sid))
    {
        return Err(unknown_data());
    }
    let pids = drivers
        .iter()
        .enumerate()
        .filter_map(|(pid, driven)| driven.contains(&sid).then_some(pid))
        .collect::<Vec<_>>();
    match pids.as_slice() {
        [] if initial_known_words(sig).iter().all(|known| *known) => Ok(()),
        [pid] => {
            for (other, proc) in flat.procs.iter().enumerate() {
                if other != *pid && has_writemem(&proc.body, sid) {
                    return Err(unknown_data());
                }
            }
            let mut known = initial_known_words(sig);
            check_known_stmt(&flat.procs[*pid].body, sid, &mut known)
        }
        _ => Err(unknown_data()),
    }
}

fn initial_known_words(sig: &hdl_ir::elab::FlatSig) -> Vec<bool> {
    let depth = sig.mem.unwrap_or(0);
    let flat_w = sig.width.max(1).saturating_mul(depth);
    let known = sig
        .init
        .as_ref()
        .is_some_and(|value| known_literal(value) && value.width() >= flat_w);
    vec![known; depth]
}

fn check_known_stmt(stmt: &Stmt, sid: SigId, known: &mut [bool]) -> Result<(), String> {
    match stmt {
        Stmt::Spanned { inner, .. } => check_known_stmt(inner, sid, known),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                check_known_stmt(stmt, sid, known)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, nba } => check_known_assign(lhs, rhs, *nba, sid, known),
        Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => reject_target_write(lhs, sid),
        Stmt::If { .. } | Stmt::Case { .. } | Stmt::For { .. } | Stmt::Repeat { .. } => {
            check_control_flow(stmt, sid, known)
        }
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => {
            check_known_stmt(stmt, sid, known)
        }
        Stmt::SysCall { name, args, .. } => check_known_syscall(name, args, sid, known),
        _ => Ok(()),
    }
}

fn check_known_assign(
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
    sid: SigId,
    known: &mut [bool],
) -> Result<(), String> {
    if !drives_expr(lhs, sid) {
        return Ok(());
    }
    if nba {
        return Err(unknown_data());
    }
    match (lhs, rhs) {
        (Expr::Sig(_), Expr::Lit(value)) if known_literal(value) => {
            known.fill(true);
            Ok(())
        }
        (Expr::Idx { e, i }, Expr::Lit(value)) if known_literal(value) => {
            let Expr::Sig(base) = e.as_ref() else {
                return Err(unknown_data());
            };
            let Expr::Lit(index_value) = i.as_ref() else {
                return Err(unknown_data());
            };
            if index_value.width() > 128 || !known_literal(index_value) {
                return Err(unknown_data());
            }
            let Ok(index) = usize::try_from(super::codegen::value_to_u128(index_value)) else {
                return Err(unknown_data());
            };
            if base != &sid || index >= known.len() {
                return Err(unknown_data());
            }
            known[index] = true;
            Ok(())
        }
        _ => Err(unknown_data()),
    }
}

fn check_control_flow(stmt: &Stmt, sid: SigId, known: &mut [bool]) -> Result<(), String> {
    if drives_stmt(stmt, sid) {
        return Err(unknown_data());
    }
    match stmt {
        Stmt::If { then, els, .. } => {
            check_known_stmt(then, sid, known)?;
            if let Some(els) = els {
                check_known_stmt(els, sid, known)?;
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                check_known_stmt(body, sid, known)?;
            }
            if let Some(body) = default {
                check_known_stmt(body, sid, known)?;
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            check_known_stmt(init, sid, known)?;
            check_known_stmt(step, sid, known)?;
            check_known_stmt(body, sid, known)?;
        }
        Stmt::Repeat { body, .. } => check_known_stmt(body, sid, known)?,
        _ => {}
    }
    Ok(())
}

fn check_known_syscall(
    name: &str,
    args: &[Expr],
    sid: SigId,
    known: &[bool],
) -> Result<(), String> {
    if !is_writemem(name) || call_memory(args) != Some(sid) {
        return Ok(());
    }
    if known.iter().all(|known| *known) {
        Ok(())
    } else {
        Err(unknown_data())
    }
}

fn reject_target_write(lhs: &Expr, sid: SigId) -> Result<(), String> {
    if drives_expr(lhs, sid) {
        Err(unknown_data())
    } else {
        Ok(())
    }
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

fn has_writemem(stmt: &Stmt, sid: SigId) -> bool {
    let mut found = false;
    walk_stmt(stmt, &mut |stmt| {
        if let Stmt::SysCall { name, args, .. } = stmt {
            found |= is_writemem(name) && call_memory(args) == Some(sid);
        }
    });
    found
}

fn call_memory(args: &[Expr]) -> Option<SigId> {
    match args.get(1) {
        Some(Expr::Sig(sid)) => Some(*sid),
        _ => None,
    }
}

fn is_writemem(name: &str) -> bool {
    matches!(name, "writememh" | "writememb")
}

fn unknown_data() -> String {
    "memory file task unknown data".into()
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
