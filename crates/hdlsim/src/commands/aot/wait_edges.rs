//! Wait-statement analysis over the design's statement trees: the
//! maximum sensitivity-list width (sizing the generated event queues)
//! and whether any `wait` carries an `iff` guard (selecting the
//! process-loop shape). Also emits the wait-related `Sim` struct fields
//! and constructor entries (each feature module emits its own fields).

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::Stmt;
use std::fmt::Write as _;

/// Largest sensitivity list across every wait statement in the design.
pub(in super::super) fn compute_max_wait_edges(flat: &Flat) -> usize {
    let mut max_edges = 1;
    for proc in &flat.procs {
        max_wait_edges_stmt(&proc.body, &mut max_edges);
    }
    max_edges
}

fn max_wait_edges_stmt(s: &Stmt, max_edges: &mut usize) {
    match s {
        Stmt::Spanned { inner, .. } => max_wait_edges_stmt(inner, max_edges),
        Stmt::Block(ss) => {
            for s in ss {
                max_wait_edges_stmt(s, max_edges);
            }
        }
        Stmt::If { then, els, .. } => {
            max_wait_edges_stmt(then, max_edges);
            if let Some(e) = els {
                max_wait_edges_stmt(e, max_edges);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                max_wait_edges_stmt(body, max_edges);
            }
            if let Some(d) = default {
                max_wait_edges_stmt(d, max_edges);
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            max_wait_edges_stmt(init, max_edges);
            max_wait_edges_stmt(step, max_edges);
            max_wait_edges_stmt(body, max_edges);
        }
        Stmt::Wait { sens, body } => {
            *max_edges = (*max_edges).max(sens.len());
            max_wait_edges_stmt(body, max_edges);
        }
        Stmt::WaitUntil { sens, .. } => {
            *max_edges = (*max_edges).max(sens.len());
        }
        Stmt::Delay { stmt, .. } => max_wait_edges_stmt(stmt, max_edges),
        Stmt::Repeat { body, .. } => max_wait_edges_stmt(body, max_edges),
        _ => {}
    }
}

/// Whether any statement in the tree is a wait with an `iff` guard.
pub(in super::super) fn has_wait_iff_stmt(s: &Stmt) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => has_wait_iff_stmt(inner),
        Stmt::Block(ss) => ss.iter().any(has_wait_iff_stmt),
        Stmt::If { then, els, .. } => {
            has_wait_iff_stmt(then) || els.as_deref().is_some_and(has_wait_iff_stmt)
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| has_wait_iff_stmt(body))
                || default.as_deref().is_some_and(has_wait_iff_stmt)
        }
        Stmt::Delay { stmt, .. } => has_wait_iff_stmt(stmt),
        Stmt::Wait { sens, body } => {
            sens.iter().any(|e| e.iff.is_some()) || has_wait_iff_stmt(body)
        }
        Stmt::WaitUntil { sens, .. } => sens.iter().any(|e| e.iff.is_some()),
        Stmt::Repeat { body, .. } => has_wait_iff_stmt(body),
        Stmt::For {
            init, step, body, ..
        } => has_wait_iff_stmt(init) || has_wait_iff_stmt(step) || has_wait_iff_stmt(body),
        _ => false,
    }
}

impl Codegen<'_> {
    /// Emit the wait-related `Sim` struct fields, in the original order:
    /// wait_edges, wait_edge_conds (iff designs), wait_edge_len,
    /// pending_gen, then the wait-until fields (wait-until designs).
    pub(super) fn emit_wait_fields(&mut self, n_proc: usize) {
        let max_edge = self.max_wait_edges;
        writeln!(
            self.out,
            "    wait_edges: [[(u32, u8); {max_edge}]; {n_proc}],"
        )
        .expect("write to String is infallible");
        if self.has_wait_iff {
            writeln!(
                self.out,
                "    wait_edge_conds: [[u32; {max_edge}]; {n_proc}],"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "    wait_edge_len: [u8; {n_proc}],")
            .expect("write to String is infallible");
        writeln!(self.out, "    pending_gen: [u64; {n_proc}],")
            .expect("write to String is infallible");
        if self.has_wait_until {
            self.emit_wait_until_fields(n_proc);
        }
    }

    /// Emit the wait-related `Sim` constructor entries, mirroring
    /// `emit_wait_fields`.
    pub(super) fn emit_wait_ctor(&mut self, n_proc: usize) {
        let max_edge = self.max_wait_edges;
        writeln!(
            self.out,
            "            wait_edges: [[(0, 0); {max_edge}]; {n_proc}],"
        )
        .expect("write to String is infallible");
        if self.has_wait_iff {
            writeln!(
                self.out,
                "            wait_edge_conds: [[u32::MAX; {max_edge}]; {n_proc}],"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "            wait_edge_len: [0; {n_proc}],")
            .expect("write to String is infallible");
        writeln!(self.out, "            pending_gen: [0; {n_proc}],")
            .expect("write to String is infallible");
        if self.has_wait_until {
            self.emit_wait_until_ctor(n_proc);
        }
    }

    fn emit_wait_until_fields(&mut self, n_proc: usize) {
        writeln!(self.out, "    wait_until_state: [WaitState; {n_proc}],")
            .expect("write to String is infallible");
        writeln!(self.out, "    wait_timeout_gen: [u64; {n_proc}],")
            .expect("write to String is infallible");
    }

    fn emit_wait_until_ctor(&mut self, n_proc: usize) {
        writeln!(
            self.out,
            "            wait_until_state: [WaitState::Idle; {n_proc}],"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            wait_timeout_gen: [0; {n_proc}],")
            .expect("write to String is infallible");
    }
}
