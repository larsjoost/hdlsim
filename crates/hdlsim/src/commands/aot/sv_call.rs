//! X-mask propagation through function calls in 4-state mode.
//!
//! Currently supports pass-through functions — bodies that are a single
//! assignment of a formal parameter to the return slot (e.g. Verilog
//! `identity = value;`). For these, the output X mask equals the
//! corresponding argument's X mask. All other functions return `None`,
//! keeping the 2-state fallback.

use super::codegen::Codegen;
use hdl_ir::{Expr, Stmt};

/// X-mask code for a function call. Returns `Some(code)` when the callee
/// is a detected pass-through (output X = the passed-through argument's
/// X); `None` for all other functions, keeping the caller's fallback.
pub(super) fn call_fragment_x(cg: &Codegen, name: &str, args: &[Expr]) -> Option<String> {
    let arg_real = |arg: &Expr| cg.expr_is_real(arg);
    let idx = super::funcall::lookup::resolve_call(cg.flat, name, args, &arg_real)?;
    let f = &cg.flat.functions[idx];
    let arg_index = pass_through_arg(f.body.as_ref(), f.arity)?;
    let arg = args.get(arg_index)?;
    cg.fragment_x(arg)
}

/// Detect a pass-through body: a single assignment of formal `k` to the
/// return slot 0, possibly wrapped in `Spanned`/`Block`. Returns the
/// zero-based argument index when detected.
fn pass_through_arg(stmt: &Stmt, arity: usize) -> Option<usize> {
    match stmt {
        Stmt::Spanned { inner, .. } => pass_through_arg(inner, arity),
        Stmt::Block(ss) if ss.len() == 1 => pass_through_arg(&ss[0], arity),
        Stmt::Assign {
            lhs,
            rhs,
            nba: false,
        } => {
            let Expr::Sig(lhs_id) = lhs else {
                return None;
            };
            if *lhs_id != 0 {
                return None;
            }
            let Expr::Sig(rhs_id) = rhs else {
                return None;
            };
            let k = *rhs_id as usize;
            if k >= 1 && k <= arity {
                Some(k - 1)
            } else {
                None
            }
        }
        _ => None,
    }
}
