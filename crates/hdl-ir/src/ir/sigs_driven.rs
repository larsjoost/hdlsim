//! Lvalue-driven collection over statement IR: `Stmt::collect_driven`
//! (all driven roots, for ownership/partitioning analyses) and
//! `Stmt::collect_nba_driven` (non-blocking forms only — those writes land
//! in the NBA region and are delta-delayed). Split out of `sigs.rs` to keep
//! it at its standards baseline.

use super::{SigId, Stmt};

impl Stmt {
    /// Driven roots of non-blocking (`<=` / VHDL signal assignment) forms
    /// only — those writes land in the NBA region and are delta-delayed.
    pub fn collect_nba_driven(&self, out: &mut Vec<SigId>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_nba_driven(out),
            Stmt::Assign { lhs, nba, .. } => {
                if *nba {
                    lhs.collect_driven(out);
                }
            }
            Stmt::AssignDelayed { lhs, .. } => lhs.collect_driven(out),
            Stmt::Block(ss) => {
                for s in ss {
                    s.collect_nba_driven(out);
                }
            }
            Stmt::If { then, els, .. } => {
                then.collect_nba_driven(out);
                if let Some(e) = els {
                    e.collect_nba_driven(out);
                }
            }
            Stmt::Case { items, default, .. } => {
                for (_, b) in items {
                    b.collect_nba_driven(out);
                }
                if let Some(d) = default {
                    d.collect_nba_driven(out);
                }
            }
            Stmt::Delay { stmt, .. } => stmt.collect_nba_driven(out),
            Stmt::Wait { body, .. } => body.collect_nba_driven(out),
            Stmt::For {
                init, step, body, ..
            } => {
                init.collect_nba_driven(out);
                step.collect_nba_driven(out);
                body.collect_nba_driven(out);
            }
            Stmt::Repeat { body, .. } => body.collect_nba_driven(out),
            _ => {}
        }
    }
}

impl Stmt {
    /// All signal ids this statement drives (lvalue roots of its assignment
    /// forms) — used for ownership/partitioning analyses.
    pub fn collect_driven(&self, out: &mut Vec<SigId>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_driven(out),
            Stmt::Assign { lhs, .. }
            | Stmt::ProcContAssign { lhs, .. }
            | Stmt::Deassign { lhs } => lhs.collect_driven(out),
            Stmt::AssignDelayed { lhs, .. } => lhs.collect_driven(out),
            Stmt::Block(ss) => {
                for s in ss {
                    s.collect_driven(out);
                }
            }
            Stmt::If { then, els, .. } => {
                then.collect_driven(out);
                if let Some(e) = els {
                    e.collect_driven(out);
                }
            }
            Stmt::Case { items, default, .. } => {
                for (_, b) in items {
                    b.collect_driven(out);
                }
                if let Some(d) = default {
                    d.collect_driven(out);
                }
            }
            Stmt::Delay { stmt, .. } => stmt.collect_driven(out),
            Stmt::Wait { body, .. } => body.collect_driven(out),
            Stmt::WaitUntil { .. } => {}
            Stmt::For {
                init, step, body, ..
            } => {
                init.collect_driven(out);
                step.collect_driven(out);
                body.collect_driven(out);
            }
            Stmt::Repeat { body, .. } => body.collect_driven(out),
            Stmt::SysCall { .. }
            | Stmt::Return(_)
            | Stmt::ExprStmt(_)
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Null => {}
        }
    }
}
