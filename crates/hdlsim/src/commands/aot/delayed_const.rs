use super::blockconst::{literal_for, substitute, Constants};
use super::lhs::lhs_sig_ids;
use hdl_ir::elab::{Flat, FlatProc};
use hdl_ir::{Expr, ProcKind, Sens, SigId, SignalOrigin, Stmt};

pub(super) fn normalize_flat(flat: &mut Flat) -> bool {
    let source = flat.clone();
    let mut changed = false;
    for proc in &mut flat.procs {
        let mut constants = initial_constants(&source, proc);
        changed |= fold_stmt(&source, &mut proc.body, &mut constants);
    }
    changed
}

fn is_process_var(flat: &Flat, sid: SigId) -> bool {
    flat.signals.get(sid as usize).is_some_and(|sig| {
        sig.origin == SignalOrigin::ProcessVar && sig.width > 0 && sig.width <= 64
    })
}

fn initial_constants(flat: &Flat, proc: &FlatProc) -> Constants {
    let mut constants = Constants::new();
    if proc.kind != ProcKind::Initial
        && !matches!(&proc.sens, Sens::List(edges) if edges.is_empty())
    {
        return constants;
    }
    for (sid, sig) in flat.signals.iter().enumerate() {
        if !is_process_var(flat, sid as SigId) {
            continue;
        }
        if let Some(init) = &sig.init {
            if init.is_known() && init.width() == sig.width {
                constants.insert(sid as SigId, Expr::Lit(init.clone()));
            }
        }
    }
    constants
}

fn update_constants(flat: &Flat, lhs: &Expr, rhs: &Expr, nba: bool, constants: &mut Constants) {
    let mut written = Vec::new();
    lhs_sig_ids(lhs, &mut written);
    for sid in written {
        constants.remove(&sid);
    }
    if nba {
        return;
    }
    let Expr::Sig(sid) = lhs else {
        return;
    };
    if !is_process_var(flat, *sid)
        || super::expr::expr_width(flat, rhs) != flat.signals[*sid as usize].width
    {
        return;
    }
    let mut value = rhs.clone();
    substitute(&mut value, constants);
    if let Some(value) = literal_for(flat, &value) {
        constants.insert(*sid, value);
    }
}

fn fold_delayed_target(flat: &Flat, lhs: &mut Expr, constants: &Constants) -> bool {
    let Expr::Idx { e, i } = lhs else {
        return false;
    };
    let Expr::Sig(sid) = e.as_ref() else {
        return false;
    };
    if !super::const_mem::is_rw_mem(flat, *sid) {
        return false;
    }
    let mut index = i.clone();
    if !substitute(&mut index, constants) {
        return false;
    }
    let Some(index) = literal_for(flat, &index) else {
        return false;
    };
    **i = index;
    true
}

fn fold_stmt(flat: &Flat, stmt: &mut Stmt, constants: &mut Constants) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => fold_stmt(flat, inner, constants),
        Stmt::Block(stmts) => {
            let mut changed = false;
            for stmt in stmts {
                changed |= fold_stmt(flat, stmt, constants);
            }
            changed
        }
        Stmt::Assign { lhs, rhs, nba } => {
            update_constants(flat, lhs, rhs, *nba, constants);
            false
        }
        Stmt::AssignDelayed { lhs, .. } => {
            let changed = fold_delayed_target(flat, lhs, constants);
            constants.clear();
            changed
        }
        _ => {
            constants.clear();
            false
        }
    }
}
