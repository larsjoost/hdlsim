//! Known-data proofs for fixed-depth memory-file writes.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, ProcKind, Sens, SigId, Stmt, Value};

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
    if flat
        .functions
        .iter()
        .any(|function| function.uplevel.iter().any(|(_, flat_id)| *flat_id == sid))
    {
        return Err(range_error());
    }
    if flat
        .procs
        .iter()
        .any(|proc| has_force_target(&proc.body, sid))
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
            if has_cross_process_range_use(flat, sid, *pid) {
                check_initial_order_ranges(flat, sid)?;
            }
            let mut known = initial_known_scalar(sig);
            let mut nba_known = false;
            check_range_stmt(
                flat,
                &flat.procs[*pid].body,
                sid,
                &mut known,
                &mut nba_known,
            )
        }
        _ if pids.len() > 1 => check_dominant_range_writes(flat, sid),
        _ => Err(range_error()),
    }
}

fn has_cross_process_range_use(flat: &Flat, sid: SigId, pid: usize) -> bool {
    flat.procs
        .iter()
        .enumerate()
        .any(|(other, proc)| other != pid && has_range_use(&proc.body, sid))
}

fn check_initial_order_ranges(flat: &Flat, sid: SigId) -> Result<(), String> {
    if !flat.assigns.is_empty()
        || flat.procs.iter().any(|proc| {
            proc.kind != ProcKind::Initial
                || !matches!(&proc.sens, Sens::List(edges) if edges.is_empty())
                || !straight_line_initial_stmt(&proc.body)
        })
    {
        return Err(range_error());
    }
    let mut known = initial_known_scalar(&flat.signals[sid as usize]);
    for proc in &flat.procs {
        check_initial_order_stmt(&proc.body, sid, &mut known)?;
    }
    Ok(())
}

fn straight_line_initial_stmt(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => straight_line_initial_stmt(inner),
        Stmt::Block(stmts) => stmts.iter().all(straight_line_initial_stmt),
        Stmt::Assign { nba, .. } => !*nba,
        Stmt::SysCall { .. } | Stmt::Null => true,
        _ => false,
    }
}

fn check_initial_order_stmt(stmt: &Stmt, sid: SigId, known: &mut bool) -> Result<(), String> {
    match stmt {
        Stmt::Spanned { inner, .. } => check_initial_order_stmt(inner, sid, known),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                check_initial_order_stmt(stmt, sid, known)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, nba } => {
            if *nba {
                return Err(range_error());
            }
            if !drives_expr(lhs, sid) {
                return Ok(());
            }
            match (lhs, rhs) {
                (Expr::Sig(base), Expr::Lit(value)) if base == &sid && known_literal(value) => {
                    *known = true;
                    Ok(())
                }
                _ => Err(range_error()),
            }
        }
        Stmt::SysCall { name, args, .. } => check_range_syscall(name, args, sid, *known),
        Stmt::Null => Ok(()),
        _ => Err(range_error()),
    }
}

fn check_dominant_range_writes(flat: &Flat, sid: SigId) -> Result<(), String> {
    for proc in &flat.procs {
        if has_range_use(&proc.body, sid) {
            let mut dominant = false;
            check_dominant_stmt(&proc.body, sid, &mut dominant)?;
        }
    }
    Ok(())
}

fn check_dominant_stmt(stmt: &Stmt, sid: SigId, dominant: &mut bool) -> Result<(), String> {
    match stmt {
        Stmt::Spanned { inner, .. } => check_dominant_stmt(inner, sid, dominant),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                check_dominant_stmt(stmt, sid, dominant)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, nba } => check_dominant_assign(lhs, rhs, *nba, sid, dominant),
        Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => reject_range_write(lhs, sid),
        Stmt::Delay { .. }
        | Stmt::Wait { .. }
        | Stmt::If { .. }
        | Stmt::Case { .. }
        | Stmt::For { .. }
        | Stmt::Repeat { .. } => Err(range_error()),
        Stmt::SysCall { name, args, .. } => {
            if is_writemem(name) && range_use(args, sid) && !*dominant {
                Err(range_error())
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

fn check_dominant_assign(
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
    sid: SigId,
    dominant: &mut bool,
) -> Result<(), String> {
    if !drives_expr(lhs, sid) {
        return Ok(());
    }
    if nba {
        return Err(range_error());
    }
    match (lhs, rhs) {
        (Expr::Sig(base), Expr::Lit(value)) if base == &sid && known_literal(value) => {
            *dominant = true;
            Ok(())
        }
        _ => Err(range_error()),
    }
}

fn initial_known_scalar(sig: &hdl_ir::elab::FlatSig) -> bool {
    sig.init.as_ref().is_some_and(known_literal)
}

fn constant_condition(flat: &Flat, cond: &Expr) -> Option<bool> {
    match cond {
        Expr::Lit(value) if known_literal(value) => value.to_u64().map(|value| value != 0),
        Expr::Sig(sid) => immutable_init_condition(flat, *sid),
        _ => None,
    }
}

fn immutable_init_condition(flat: &Flat, sid: SigId) -> Option<bool> {
    let sig = flat.signals.get(sid as usize)?;
    if sig.width == 0
        || sig.width > 64
        || sig.mem.is_some()
        || sig.res_fn.is_some()
        || matches!(
            sig.kind,
            hdl_ir::SigKind::Input | hdl_ir::SigKind::Inout | hdl_ir::SigKind::Real
        )
    {
        return None;
    }
    let init = sig.init.as_ref()?;
    if !known_literal(init)
        || flat
            .assigns
            .iter()
            .any(|assign| drives_expr(&assign.lhs, sid))
        || flat
            .functions
            .iter()
            .any(|function| function.uplevel.iter().any(|(_, flat_id)| *flat_id == sid))
    {
        return None;
    }
    for proc in &flat.procs {
        if drives_stmt(&proc.body, sid) || has_force_target(&proc.body, sid) {
            return None;
        }
    }
    init.to_u64().map(|value| value != 0)
}

fn has_force_target(stmt: &Stmt, sid: SigId) -> bool {
    let mut found = false;
    walk_stmt(stmt, &mut |stmt| {
        if let Stmt::SysCall { name, args, .. } = stmt {
            found |= matches!(name.as_str(), "force" | "release")
                && args.first().is_some_and(|target| {
                    let mut sids = Vec::new();
                    target.collect_sigs(&mut sids);
                    sids.contains(&sid)
                });
        }
    });
    found
}

fn check_range_stmt(
    flat: &Flat,
    stmt: &Stmt,
    sid: SigId,
    known: &mut bool,
    nba_known: &mut bool,
) -> Result<(), String> {
    match stmt {
        Stmt::Spanned { inner, .. } => check_range_stmt(flat, inner, sid, known, nba_known),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                check_range_stmt(flat, stmt, sid, known, nba_known)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, nba } => check_range_assign(lhs, rhs, *nba, sid, known, nba_known),
        Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => reject_range_write(lhs, sid),
        Stmt::If { cond, then, .. } if constant_condition(flat, cond) == Some(true) => {
            check_range_stmt(flat, then, sid, known, nba_known)
        }
        Stmt::If {
            cond,
            els: Some(els),
            ..
        } if constant_condition(flat, cond) == Some(false) => {
            check_range_stmt(flat, els, sid, known, nba_known)
        }
        Stmt::If {
            cond, els: None, ..
        } if constant_condition(flat, cond) == Some(false) => Ok(()),
        Stmt::If { .. } | Stmt::Case { .. } | Stmt::For { .. } | Stmt::Repeat { .. } => {
            check_range_control_flow(stmt, sid, *known)
        }
        Stmt::Delay { time_fs, stmt } => {
            check_range_delay(flat, *time_fs, stmt, sid, known, nba_known)
        }
        Stmt::Wait { body: stmt, .. } => check_range_stmt(flat, stmt, sid, known, nba_known),
        Stmt::SysCall { name, args, .. } => check_range_syscall(name, args, sid, *known),
        _ => Ok(()),
    }
}

fn check_range_delay(
    flat: &Flat,
    time_fs: u64,
    stmt: &Stmt,
    sid: SigId,
    known: &mut bool,
    nba_known: &mut bool,
) -> Result<(), String> {
    if time_fs > 0 && *nba_known {
        *known = true;
        *nba_known = false;
    }
    check_range_stmt(flat, stmt, sid, known, nba_known)
}

fn check_range_assign(
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
    sid: SigId,
    known: &mut bool,
    nba_known: &mut bool,
) -> Result<(), String> {
    if !drives_expr(lhs, sid) {
        return Ok(());
    }
    match (lhs, rhs) {
        (Expr::Sig(base), Expr::Lit(value)) if base == &sid && known_literal(value) => {
            if nba {
                *nba_known = true;
            } else {
                *known = true;
            }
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
