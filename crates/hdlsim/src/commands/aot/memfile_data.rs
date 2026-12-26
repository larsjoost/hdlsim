//! Known-data proofs for fixed-depth memory-file write data.

use hdl_ir::elab::{Flat, FlatSig};
use hdl_ir::{Expr, SigId, Stmt, Value};

pub(super) fn check_flat(flat: &Flat, drivers: &[Vec<SigId>]) -> Result<(), String> {
    for sid in memory_targets(flat) {
        check_memory_driver(flat, sid, drivers)?;
    }
    Ok(())
}

#[derive(Clone)]
struct KnownWords {
    current: Vec<bool>,
    pending: Vec<bool>,
}

#[derive(Clone, Copy)]
enum KnownWrite {
    Whole,
    Word(usize),
}

impl KnownWords {
    fn new(sig: &FlatSig) -> Self {
        let current = initial_known_words(sig);
        let pending = vec![false; current.len()];
        Self { current, pending }
    }

    fn all_current(&self) -> bool {
        self.current.iter().all(|known| *known)
    }

    fn has_pending(&self) -> bool {
        self.pending.iter().any(|known| *known)
    }

    fn apply_pending(&mut self) {
        for index in 0..self.current.len() {
            if self.pending[index] {
                self.current[index] = true;
            }
        }
        self.pending.fill(false);
    }
}

impl KnownWrite {
    fn apply(self, words: &mut [bool]) {
        match self {
            Self::Whole => words.fill(true),
            Self::Word(index) => words[index] = true,
        }
    }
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
            let mut known = KnownWords::new(sig);
            check_known_stmt(&flat.procs[*pid].body, sid, &mut known)
        }
        _ => Err(unknown_data()),
    }
}

fn initial_known_words(sig: &FlatSig) -> Vec<bool> {
    let depth = sig.mem.unwrap_or(0);
    let flat_w = sig.width.max(1).saturating_mul(depth);
    let known = sig
        .init
        .as_ref()
        .is_some_and(|value| known_literal(value) && value.width() >= flat_w);
    vec![known; depth]
}

fn check_known_stmt(stmt: &Stmt, sid: SigId, known: &mut KnownWords) -> Result<(), String> {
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
            known.apply_pending();
            check_known_stmt(stmt, sid, known)
        }
        Stmt::WaitUntil { .. } => {
            known.apply_pending();
            Ok(())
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
    known: &mut KnownWords,
) -> Result<(), String> {
    let Some(write) = known_write(lhs, rhs, sid, known.current.len())? else {
        return Ok(());
    };
    if nba {
        write.apply(&mut known.pending);
    } else {
        write.apply(&mut known.current);
    }
    Ok(())
}

fn known_write(
    lhs: &Expr,
    rhs: &Expr,
    sid: SigId,
    depth: usize,
) -> Result<Option<KnownWrite>, String> {
    if !drives_expr(lhs, sid) {
        return Ok(None);
    }
    match (lhs, rhs) {
        (Expr::Sig(_), Expr::Lit(value)) if known_literal(value) => Ok(Some(KnownWrite::Whole)),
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
            if base != &sid || index >= depth {
                return Err(unknown_data());
            }
            Ok(Some(KnownWrite::Word(index)))
        }
        _ => Err(unknown_data()),
    }
}

fn check_control_flow(stmt: &Stmt, sid: SigId, known: &mut KnownWords) -> Result<(), String> {
    if known.has_pending() {
        return Err(unknown_data());
    }
    match stmt {
        Stmt::If { then, els, .. } => check_if(then, els.as_deref(), sid, known),
        Stmt::Case { items, default, .. } => check_case(items, default.as_deref(), sid, known),
        Stmt::For {
            init, step, body, ..
        } => check_for(init, step, body, sid, known),
        Stmt::Repeat { body, .. } => check_repeat(body, sid, known),
        _ => Ok(()),
    }
}

fn check_if(
    then: &Stmt,
    els: Option<&Stmt>,
    sid: SigId,
    known: &mut KnownWords,
) -> Result<(), String> {
    let mut merged = None;
    merge_branch(&mut merged, known, then, sid)?;
    merge_branch(&mut merged, known, els.unwrap_or(&Stmt::Null), sid)?;
    assign_merged(known, merged);
    Ok(())
}

fn check_case(
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    sid: SigId,
    known: &mut KnownWords,
) -> Result<(), String> {
    let mut merged = None;
    for (_, body) in items {
        merge_branch(&mut merged, known, body, sid)?;
    }
    merge_branch(&mut merged, known, default.unwrap_or(&Stmt::Null), sid)?;
    assign_merged(known, merged);
    Ok(())
}

fn check_for(
    init: &Stmt,
    step: &Stmt,
    body: &Stmt,
    sid: SigId,
    known: &mut KnownWords,
) -> Result<(), String> {
    check_known_stmt(init, sid, known)?;
    if known.has_pending() {
        return Err(unknown_data());
    }
    let mut merged = None;
    merge_branch(&mut merged, known, &Stmt::Null, sid)?;
    let mut iteration = known.clone();
    check_known_stmt(body, sid, &mut iteration)?;
    check_known_stmt(step, sid, &mut iteration)?;
    merge_state(&mut merged, iteration)?;
    assign_merged(known, merged);
    Ok(())
}

fn check_repeat(body: &Stmt, sid: SigId, known: &mut KnownWords) -> Result<(), String> {
    let mut merged = None;
    merge_branch(&mut merged, known, &Stmt::Null, sid)?;
    merge_branch(&mut merged, known, body, sid)?;
    assign_merged(known, merged);
    Ok(())
}

fn merge_branch(
    merged: &mut Option<KnownWords>,
    incoming: &KnownWords,
    body: &Stmt,
    sid: SigId,
) -> Result<(), String> {
    let mut branch = incoming.clone();
    check_known_stmt(body, sid, &mut branch)?;
    merge_state(merged, branch)
}

fn merge_state(merged: &mut Option<KnownWords>, branch: KnownWords) -> Result<(), String> {
    if branch.has_pending() {
        return Err(unknown_data());
    }
    if let Some(current) = merged {
        for (left, right) in current.current.iter_mut().zip(&branch.current) {
            *left &= right;
        }
    } else {
        *merged = Some(branch);
    }
    Ok(())
}

fn assign_merged(known: &mut KnownWords, merged: Option<KnownWords>) {
    if let Some(merged) = merged {
        *known = merged;
    }
}

fn check_known_syscall(
    name: &str,
    args: &[Expr],
    sid: SigId,
    known: &KnownWords,
) -> Result<(), String> {
    if !is_writemem(name) || call_memory(args) != Some(sid) {
        return Ok(());
    }
    if known.all_current() {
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

pub(super) fn walk_stmt<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Stmt)) {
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
