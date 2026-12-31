use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, SignalOrigin, Stmt};
use std::collections::BTreeSet;

pub(super) fn proven_in_bounds(flat: &Flat, index: &Expr, mem: SigId) -> bool {
    let Some(sig) = flat.signals.get(mem as usize) else {
        return false;
    };
    let Some(depth) = sig.mem else {
        return false;
    };
    index_values(flat, index).is_some_and(|values| {
        !values.is_empty() && values.into_iter().all(|value| value < depth as u128)
    })
}

fn index_values(flat: &Flat, index: &Expr) -> Option<BTreeSet<u128>> {
    match index {
        Expr::Sig(sid) => process_var_values(flat, *sid),
        Expr::Bin {
            op: BinOp::Sub,
            l,
            r,
        } => {
            if super::expr::const_eval(r) != Some(0) {
                return None;
            }
            index_values(flat, l)
        }
        _ => None,
    }
}

fn process_var_values(flat: &Flat, sid: SigId) -> Option<BTreeSet<u128>> {
    let sig = flat.signals.get(sid as usize)?;
    if sig.origin != SignalOrigin::ProcessVar
        || sig.width == 0
        || sig.width > 64
        || sig.mem.is_some()
    {
        return None;
    }
    let init = sig.init.as_ref()?;
    if !init.is_known() || init.real || init.width() != sig.width {
        return None;
    }
    let mut values = BTreeSet::new();
    values.insert(u128::from(init.to_u64()?));
    if flat.assigns.iter().any(|assign| drives(&assign.lhs, sid))
        || flat
            .functions
            .iter()
            .any(|function| function.uplevel.iter().any(|(_, flat_id)| *flat_id == sid))
    {
        return None;
    }
    let mut writers = 0;
    for proc in &flat.procs {
        if has_force_target(&proc.body, sid) {
            return None;
        }
        let mut driven = Vec::new();
        proc.body.collect_driven(&mut driven);
        writers += usize::from(driven.contains(&sid));
        collect_assignment_values(flat, &proc.body, sid, sig.width, &mut values)?;
    }
    (writers <= 1).then_some(values)
}

fn collect_assignment_values(
    flat: &Flat,
    stmt: &Stmt,
    sid: SigId,
    width: usize,
    values: &mut BTreeSet<u128>,
) -> Option<()> {
    let mut result = Some(());
    super::delayed::walk_stmt(stmt, &mut |stmt| {
        if result.is_none() {
            return;
        }
        match stmt {
            Stmt::Assign { lhs, rhs, nba } if drives(lhs, sid) => {
                if *nba
                    || !matches!(lhs, Expr::Sig(base) if base == &sid)
                    || super::expr::expr_width(flat, rhs) != width
                {
                    result = None;
                } else if let Some(value) = super::expr::const_eval(rhs) {
                    values.insert(value);
                } else {
                    result = None;
                }
            }
            Stmt::AssignDelayed { lhs, .. }
            | Stmt::ProcContAssign { lhs, .. }
            | Stmt::Deassign { lhs }
                if drives(lhs, sid) =>
            {
                result = None;
            }
            _ => {}
        }
    });
    result
}

fn has_force_target(stmt: &Stmt, sid: SigId) -> bool {
    let mut found = false;
    super::delayed::walk_stmt(stmt, &mut |stmt| {
        if let Stmt::SysCall { name, args, .. } = stmt {
            found |= matches!(name.as_str(), "force" | "release")
                && args.first().is_some_and(|target| mentions(target, sid));
        }
    });
    found
}

fn drives(expr: &Expr, sid: SigId) -> bool {
    let mut driven = Vec::new();
    expr.collect_driven(&mut driven);
    driven.contains(&sid)
}

fn mentions(expr: &Expr, sid: SigId) -> bool {
    let mut signals = Vec::new();
    expr.collect_sigs(&mut signals);
    signals.contains(&sid)
}
