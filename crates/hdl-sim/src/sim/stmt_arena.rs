//! The statement arena: every process body interned once into `Rc<[Stmt]>`
//! lists with per-statement child-list ids (`StmtMeta`), built eagerly at
//! construction from `flat`.
//!
//! The frame machine used to deep-clone statement trees — whole loop bodies
//! per iteration (every concurrent statement lowers to a `For` forever
//! loop, so this fired on nearly every process wake), process bodies per
//! re-activation, branch bodies per execution — and profiling showed the
//! resulting malloc/free/drop churn as roughly half of all wall time.
//! Frames now reference lists by id; nothing on the execution path clones
//! a statement.
//!
//! List ids are deterministic (flat process order, pre-order within a
//! body), and the arena is not checkpointed — it is rebuilt identically
//! after a restore, so encoded frame ids stay valid. `Spanned` wrappers
//! are preserved (each branch/loop body interns as a 1-element list), so
//! per-statement `StmtExec` coverage events fire exactly as before.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use std::rc::Rc;

use super::{Simulator, StmtList, StmtMeta};
use hdl_ir::Stmt;

impl Simulator {
    /// Intern every process body into the arena. Deterministic ids: flat
    /// process order, pre-order within each body.
    pub(super) fn build_stmt_arena(&mut self) {
        for i in 0..self.flat.procs.len() {
            let root = intern_list(
                &mut self.stmt_lists,
                std::slice::from_ref(&self.flat.procs[i].body),
            );
            self.proc_roots.push(root);
        }
        // Function/procedure bodies: one stable heap copy each, so procedure
        // calls execute the body by reference (cheap `Rc` clone) instead of
        // deep-cloning the `FlatFunc` per call — and node addresses stay
        // valid as memo keys for the simulator's whole lifetime.
        self.fn_bodies = self
            .flat
            .functions
            .iter()
            .map(|f| std::sync::Arc::clone(&f.body))
            .collect();
        // Also intern each body as an arena list so it can be pushed as a
        // frame on the process stack (wait-in-procedure support).
        self.fn_body_lists = self
            .flat
            .functions
            .iter()
            .map(|f| intern_list(&mut self.stmt_lists, std::slice::from_ref(&f.body)))
            .collect();
    }
}

/// Intern one statement list (and, recursively, every child list of every
/// statement in it) into `lists`; returns the new list's id.
fn intern_list(lists: &mut Vec<StmtList>, list: &[Stmt]) -> u32 {
    let id = lists.len() as u32;
    // Reserve the id first: child interning recurses back into `lists`.
    lists.push(StmtList {
        stmts: Rc::from(Vec::new()),
        meta: Rc::from(Vec::new()),
    });
    let mut metas = Vec::with_capacity(list.len());
    for s in list {
        metas.push(intern_stmt(lists, s));
    }
    let slot = &mut lists[id as usize];
    slot.stmts = Rc::from(list.to_vec().into_boxed_slice());
    slot.meta = Rc::from(metas);
    id
}

/// Intern a single-statement body (a branch, loop part, or wait
/// continuation) as a 1-element list, keeping any `Spanned` wrapper so the
/// executor's per-statement events stay identical.
fn intern_body(lists: &mut Vec<StmtList>, s: &Stmt) -> u32 {
    intern_list(lists, std::slice::from_ref(s))
}

/// The child-list ids of one statement. `Spanned` flattens: the inner
/// statement shares the slot, so its meta is the inner statement's.
fn intern_stmt(lists: &mut Vec<StmtList>, s: &Stmt) -> StmtMeta {
    match s {
        Stmt::Spanned { inner, .. } => intern_stmt(lists, inner),
        Stmt::Block(ss) => StmtMeta::Block {
            list: intern_list(lists, ss),
        },
        Stmt::If { then, els, .. } => StmtMeta::If {
            then: intern_body(lists, then),
            els: els.as_deref().map(|e| intern_body(lists, e)),
        },
        Stmt::Case { items, default, .. } => StmtMeta::Case {
            items: items.iter().map(|(_, b)| intern_body(lists, b)).collect(),
            default: default.as_deref().map(|d| intern_body(lists, d)),
        },
        Stmt::For {
            init, step, body, ..
        } => StmtMeta::For {
            init: intern_body(lists, init),
            step: intern_body(lists, step),
            body: intern_body(lists, body),
        },
        Stmt::Repeat { body, .. } => StmtMeta::Repeat {
            body: intern_body(lists, body),
        },
        Stmt::Delay { stmt, .. } => StmtMeta::Delay {
            body: intern_body(lists, stmt),
        },
        Stmt::Wait { body, .. } => StmtMeta::Wait {
            body: intern_body(lists, body),
        },
        // Childless: assignments, syscalls, `wait until` (no body), control.
        _ => StmtMeta::None,
    }
}
