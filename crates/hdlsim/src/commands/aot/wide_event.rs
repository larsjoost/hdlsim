use super::codegen::Codegen;
use super::lhs::lhs_sig_ids;
use super::wide::value_to_chunks;
use hdl_ir::elab::Flat;
use hdl_ir::{Edge, EdgeKind, Expr, Sens, SigId, Stmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) fn wide_signals(flat: &Flat, edge_sigs: &[SigId]) -> BTreeSet<SigId> {
    let mut wide: BTreeSet<SigId> = edge_sigs
        .iter()
        .copied()
        .filter(|sid| super::wide::is_wide(flat, *sid))
        .collect();
    for proc in &flat.procs {
        if let Sens::List(edges) = &proc.sens {
            add_edges(flat, edges, &mut wide);
        }
        collect_wait_signals(flat, &proc.body, &mut wide);
    }
    wide
}

fn add_edges(flat: &Flat, edges: &[Edge], wide: &mut BTreeSet<SigId>) {
    for edge in edges {
        if super::wide::is_wide(flat, edge.sig) {
            wide.insert(edge.sig);
        }
    }
}

fn collect_wait_compound(flat: &Flat, stmt: &Stmt, wide: &mut BTreeSet<SigId>) {
    match stmt {
        Stmt::Spanned { inner, .. } => collect_wait_signals(flat, inner, wide),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                collect_wait_signals(flat, stmt, wide);
            }
        }
        Stmt::If { then, els, .. } => {
            collect_wait_signals(flat, then, wide);
            if let Some(els) = els.as_deref() {
                collect_wait_signals(flat, els, wide);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                collect_wait_signals(flat, body, wide);
            }
            if let Some(default) = default.as_deref() {
                collect_wait_signals(flat, default, wide);
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            for stmt in [init, step, body] {
                collect_wait_signals(flat, stmt, wide);
            }
        }
        _ => {}
    }
}

fn collect_wait_signals(flat: &Flat, stmt: &Stmt, wide: &mut BTreeSet<SigId>) {
    match stmt {
        Stmt::Wait { sens, body } => {
            add_edges(flat, sens, wide);
            collect_wait_signals(flat, body, wide);
        }
        Stmt::WaitUntil { sens, .. } => add_edges(flat, sens, wide),
        Stmt::Delay { stmt, .. } | Stmt::Repeat { body: stmt, .. } => {
            collect_wait_signals(flat, stmt, wide);
        }
        _ => collect_wait_compound(flat, stmt, wide),
    }
}

pub(super) fn check_flat(flat: &Flat, edge_sigs: &[SigId]) -> Result<(), String> {
    let wide = wide_signals(flat, edge_sigs);
    if wide.is_empty() {
        return Ok(());
    }
    for sid in &wide {
        if !super::wide_whole::proven_known_signal(flat, *sid) {
            return Err("wide event signal requires proven-known storage".into());
        }
    }
    for assign in &flat.assigns {
        let mut sigs = Vec::new();
        assign.lhs.collect_sigs(&mut sigs);
        assign.rhs.collect_sigs(&mut sigs);
        if sigs.iter().any(|sid| wide.contains(sid)) {
            return Err("wide event signal in continuous assignment".into());
        }
    }
    for proc in &flat.procs {
        check_stmt(flat, &wide, &proc.body)?;
    }
    for function in &flat.functions {
        check_stmt(flat, &wide, &function.body)?;
    }
    Ok(())
}

fn targets(lhs: &Expr, wide: &BTreeSet<SigId>) -> bool {
    let mut sigs = Vec::new();
    lhs_sig_ids(lhs, &mut sigs);
    sigs.iter().any(|sid| wide.contains(sid))
}

fn check_assign(
    flat: &Flat,
    wide: &BTreeSet<SigId>,
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
) -> Result<(), String> {
    if !targets(lhs, wide) {
        return Ok(());
    }
    if nba
        && matches!(lhs, Expr::Sig(_))
        && super::wide_whole::whole_replicate(flat, lhs, rhs).is_some()
    {
        return Ok(());
    }
    Err("unsupported wide event write".into())
}

fn check_other_target(lhs: &Expr, wide: &BTreeSet<SigId>) -> Result<(), String> {
    if targets(lhs, wide) {
        Err("unsupported wide event write".into())
    } else {
        Ok(())
    }
}

fn check_sens(sens: &[Edge], wide: &BTreeSet<SigId>) -> Result<(), String> {
    if sens.iter().any(|edge| wide.contains(&edge.sig)) {
        Err("wide event signal in wait sensitivity".into())
    } else {
        Ok(())
    }
}

fn check_compound(flat: &Flat, wide: &BTreeSet<SigId>, stmt: &Stmt) -> Result<(), String> {
    match stmt {
        Stmt::Spanned { inner, .. } => check_stmt(flat, wide, inner),
        Stmt::Block(stmts) => stmts.iter().try_for_each(|s| check_stmt(flat, wide, s)),
        Stmt::If { then, els, .. } => {
            check_stmt(flat, wide, then)?;
            if let Some(els) = els.as_deref() {
                check_stmt(flat, wide, els)?;
            }
            Ok(())
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                check_stmt(flat, wide, body)?;
            }
            if let Some(default) = default.as_deref() {
                check_stmt(flat, wide, default)?;
            }
            Ok(())
        }
        Stmt::For {
            init, step, body, ..
        } => [init, step, body]
            .into_iter()
            .try_for_each(|s| check_stmt(flat, wide, s)),
        _ => Ok(()),
    }
}

fn check_stmt(flat: &Flat, wide: &BTreeSet<SigId>, stmt: &Stmt) -> Result<(), String> {
    match stmt {
        Stmt::Assign { lhs, rhs, nba } => check_assign(flat, wide, lhs, rhs, *nba),
        Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => check_other_target(lhs, wide),
        Stmt::Delay { stmt, .. } | Stmt::Repeat { body: stmt, .. } => check_stmt(flat, wide, stmt),
        Stmt::Wait { sens, body } => {
            check_sens(sens, wide)?;
            check_stmt(flat, wide, body)
        }
        Stmt::WaitUntil { sens, .. } => check_sens(sens, wide),
        _ => check_compound(flat, wide, stmt),
    }
}

impl Codegen<'_> {
    fn has_wide_events(&self) -> bool {
        !wide_signals(self.flat, &self.edge_sigs).is_empty()
    }

    pub(super) fn emit_wide_event_field(&mut self) {
        if self.has_wide_events() {
            writeln!(self.out, "    wide_prev: Vec<Vec<u64>>,")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_wide_event_ctor(&mut self) {
        if !self.has_wide_events() {
            return;
        }
        writeln!(self.out, "            wide_prev: vec![").expect("write to String is infallible");
        for wide in &self.wide_sigs {
            let sig = &self.flat.signals[wide.sid as usize];
            let chunks = match &sig.init {
                Some(value) => value_to_chunks(value, wide.n_chunks),
                None => vec![0; wide.n_chunks],
            };
            let init = chunks
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(self.out, "                vec![{init}],")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "            ],").expect("write to String is infallible");
    }

    pub(super) fn emit_wide_event_capture(&mut self, widx: usize, sid: SigId, pad: &str) {
        if !self.edge_sigs.contains(&sid) {
            return;
        }
        let ty = self.ty;
        writeln!(
            self.out,
            "{pad}if self.wide_read({widx}, 0, 1) != (value[0] & 1) as {ty} {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}    self.sig_edge_prev[{sid}] = self.wide_read({widx}, 0, 1);"
        )
        .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{pad}    self.sig_edge_prev_x[{sid}] = 0;")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}    self.sig_evt[{sid}] = self.cur_gen;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub(super) fn wide_edge_condition(&self, edge: &Edge) -> Option<String> {
        if edge.kind != EdgeKind::Any {
            return None;
        }
        let widx = self.wide_index(edge.sig)?;
        let base = format!("(self.wide_prev[{widx}] != self.wide[{widx}])");
        if let Some(iff) = &edge.iff {
            let cond = self.gen_expr(iff);
            Some(format!("({base} && ({cond}) != 0)"))
        } else {
            Some(base)
        }
    }

    pub(super) fn emit_wide_prev_update(&mut self, sid: SigId, pad: &str) -> bool {
        let Some(widx) = self.wide_index(sid) else {
            return false;
        };
        writeln!(
            self.out,
            "{pad}self.wide_prev[{widx}] = self.wide[{widx}].clone();"
        )
        .expect("write to String is infallible");
        true
    }

    pub(super) fn gen_wide_edge(&self, sid: SigId, rising: bool) -> Option<String> {
        let widx = self.wide_index(sid)?;
        let (prev, cur) = if rising { (0, 1) } else { (1, 0) };
        let ty = self.ty;
        Some(format!(
            "{ty}::from(self.cur_gen.saturating_sub(self.sig_evt[{sid}]) <= 1 && self.sig_edge_prev[{sid}] == {prev} && self.wide_read({widx}, 0, 1) == {cur})"
        ))
    }
}
