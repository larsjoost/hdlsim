//! Fallback-reason locus annotation: where in the source an unsupported
//! construct sits, for the AOT capability check's `file:line:col` suffix.

use hdl_ir::elab::Flat;
use hdl_ir::{debug, Stmt};
use hdl_syntax::source::{SourceDb, Span};

/// ` (at loc)` suffix for a concurrent assign's recorded source location.
pub(super) fn at_suffix(at: &Option<String>, reason: String) -> String {
    match at {
        Some(loc) => format!("{reason} (at {loc})"),
        None => reason,
    }
}

/// `process {i}: <reason>`, annotated with the innermost failing statement's
/// `file:line:col` (see [`annotate`]).
pub(super) fn annotate_process(
    flat: &Flat,
    db: &SourceDb,
    i: usize,
    body: &Stmt,
    reason: String,
) -> String {
    format!("process {i}: {}", annotate(flat, db, body, reason))
}

/// Append the innermost failing statement's `file:line:col` to a capability
/// reason. Spans are not threaded through the per-expression checks; on the
/// once-per-run fallback path the statement walk is simply re-run, and the
/// finest spanned statement whose subtree still fails is the locus.
pub(super) fn annotate(flat: &Flat, db: &SourceDb, body: &Stmt, reason: String) -> String {
    if reason.contains(" (at ") {
        return reason;
    }
    match failing_span(flat, body) {
        Some(span) => format!("{reason} (at {})", debug::span_loc(span, db)),
        None => reason,
    }
}

/// The finest spanned statement whose subtree fails the capability check:
/// descend while the wrapped subtree fails, and fall back to the enclosing
/// span when the failure sits between spans.
fn failing_span(flat: &Flat, s: &Stmt) -> Option<Span> {
    let children: Vec<&Stmt> = match s {
        Stmt::Spanned { inner, span } => {
            if super::check::check_stmt(flat, inner).is_err() {
                return Some(failing_span(flat, inner).unwrap_or(*span));
            }
            return None;
        }
        Stmt::Block(ss) => ss.iter().collect(),
        Stmt::If { then, els, .. } => {
            let mut v = vec![then.as_ref()];
            if let Some(e) = els {
                v.push(e);
            }
            v
        }
        Stmt::Case { items, default, .. } => {
            let mut v: Vec<&Stmt> = items.iter().map(|(_, body)| body).collect();
            if let Some(d) = default {
                v.push(d);
            }
            v
        }
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => vec![stmt.as_ref()],
        Stmt::For {
            init, step, body, ..
        } => vec![init.as_ref(), step.as_ref(), body.as_ref()],
        Stmt::Repeat { body, .. } => vec![body.as_ref()],
        _ => Vec::new(),
    };
    children.into_iter().find_map(|c| failing_span(flat, c))
}
