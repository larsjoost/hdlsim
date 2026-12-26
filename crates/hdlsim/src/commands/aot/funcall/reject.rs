//! Rejection-cause recording and per-function capability memoization for
//! the AOT funcall capability check.
//!
//! The capability check aborts at the first unsupported construct, but the
//! fallback WARN names the aborting call site (PR #500) — which can sit
//! several callee frames away from the real cause (a tb call into one
//! package function whose body calls another package's function whose body
//! holds the unsupported statement). The cause recorder lets the deepest
//! reject site annotate the WARN with the failing function, what was
//! unsupported, and — where the statement tree carries a span — the source
//! location inside that function's body.
//!
//! The memo table exists because the same function is re-checked once per
//! referencing call site (a 624× re-walk was measured on a real design); a
//! check depends only on the immutable `Flat`, so one result per index per
//! run is sound. An in-progress marker turns recursive check cycles (the
//! subset cannot compile recursion) into a rejection instead of a hang.

use std::cell::RefCell;

use super::lookup::display_name;
use hdl_ir::Expr;
use hdl_syntax::source::{SourceDb, Span};

/// The deepest recorded reject: which function's body rejected, what was
/// unsupported, and the finest spanned statement in its subtree.
pub(in super::super) struct Cause {
    func: String,
    detail: String,
    span: Option<Span>,
}

impl Cause {
    /// `func: detail (at file:line:col)` for the fallback WARN.
    pub(in super::super) fn render(&self, db: &SourceDb) -> String {
        match self.span {
            Some(span) => format!(
                "{}: {} (at {})",
                self.func,
                self.detail,
                hdl_ir::debug::span_loc(span, db)
            ),
            None => format!("{}: {}", self.func, self.detail),
        }
    }
}

thread_local! {
    static CAUSE: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
    static SPAN: RefCell<Option<Span>> = const { RefCell::new(None) };
    /// 0 unknown, 1 supported, 2 rejected, 3 check in progress.
    static MEMO: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Record what was unsupported and in whose body. The deepest site notes
/// first, so the first detail wins (outer layers' propagation notes are
/// skipped).
pub(super) fn note_detail(func: &str, detail: String) {
    CAUSE.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = Some((func.to_string(), detail));
        }
    });
}

/// A cause note captured aside instead of recorded, with its span.
#[derive(Clone)]
pub(super) struct Captured {
    func: String,
    detail: String,
    span: Option<Span>,
}

/// Run `f` with cause recording captured aside: nothing `f` does reaches
/// the global collector. Used around candidate-filter walks, where
/// rejected candidates are scanned (and note) even though the call may
/// resolve to a different, supported overload — their notes would
/// pollute the cause for the real abort.
pub(super) fn capture<R>(f: impl FnOnce() -> R) -> (R, Option<Captured>) {
    let saved_cause = CAUSE.with(|c| c.borrow_mut().take());
    let saved_span = SPAN.with(|s| s.borrow_mut().take());
    let r = f();
    let cause = CAUSE.with(|c| c.borrow_mut().take());
    let span = SPAN.with(|s| s.borrow_mut().take());
    CAUSE.with(|c| *c.borrow_mut() = saved_cause);
    SPAN.with(|s| *s.borrow_mut() = saved_span);
    let captured = cause.map(|(func, detail)| Captured { func, detail, span });
    (r, captured)
}

/// Fill the collector from a captured note when it is still empty
/// (first-wins, like a direct note). Called when a lookup fails because
/// every viable candidate was support-rejected — the captured note is
/// then the true deepest cause.
pub(super) fn replay(captured: Captured) {
    let Captured { func, detail, span } = captured;
    CAUSE.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = Some((func, detail));
        }
    });
    if let Some(span) = span {
        SPAN.with(|s| {
            let mut s = s.borrow_mut();
            if s.is_none() {
                *s = Some(span);
            }
        });
    }
}

/// Record the finest spanned statement seen on the failing path.
pub(super) fn note_span(span: Span) {
    SPAN.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_none() {
            *s = Some(span);
        }
    });
}

/// Take the recorded cause (leaving `None`) for the fallback WARN.
pub(in super::super) fn take_cause() -> Option<Cause> {
    let detail = CAUSE.take();
    let span = SPAN.take();
    detail.map(|(func, detail)| Cause { func, detail, span })
}

/// Reset the cause recorder and the capability memo: called once per
/// codegen pass, before the check runs (a memo result is only valid for
/// the immutable `Flat` of one pass).
pub(in super::super) fn reset() {
    CAUSE.with(|c| *c.borrow_mut() = None);
    SPAN.with(|s| *s.borrow_mut() = None);
    MEMO.with(|m| m.borrow_mut().clear());
}

/// Memoized capability check: one result per function index per pass. A
/// re-entry while a check is in progress is a recursion cycle — rejected,
/// since the subset cannot compile recursive calls.
pub(super) fn memo(index: usize, compute: impl FnOnce() -> bool) -> bool {
    let cached = MEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() <= index {
            m.resize(index + 1, 0);
        }
        m[index]
    });
    match cached {
        1 => return true,
        2 | 3 => return false,
        _ => {}
    }
    MEMO.with(|m| m.borrow_mut()[index] = 3);
    let supported = compute();
    MEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > index {
            m[index] = if supported { 1 } else { 2 };
        }
    });
    supported
}

/// A short variant name for an unsupported expression, for the cause text.
pub(super) fn expr_kind(e: &Expr) -> String {
    match e {
        Expr::Lit(_) => "literal".to_string(),
        Expr::Real(_) => "real literal".to_string(),
        Expr::Sig(_) => "signal read".to_string(),
        Expr::Un { .. } => "unary op".to_string(),
        Expr::Bin { .. } => "binary op".to_string(),
        Expr::Cond { .. } => "conditional".to_string(),
        Expr::Signed(_) => "signed cast".to_string(),
        Expr::Resize { .. } => "resize".to_string(),
        Expr::ToInt(_) => "to-int".to_string(),
        Expr::Concat(_) => "concat".to_string(),
        Expr::Sel { .. } => "select".to_string(),
        Expr::Idx { .. } => "index".to_string(),
        Expr::Replicate { .. } => "replicate".to_string(),
        Expr::Stream { .. } => "stream".to_string(),
        Expr::Call { name, .. } => format!("call '{}'", display_name(name)),
        _ => "expression".to_string(),
    }
}
