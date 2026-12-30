//! X-mask propagation through function calls in 4-state mode.
//!
//! Supports simple function bodies — a single assignment to the return
//! slot whose RHS is a formal, literal, unary op on a formal, or bitwise
//! op on formals/literals. For these, the output X mask is computed
//! exactly from the call-site arguments. All other function shapes
//! return `None`, keeping the 2-state fallback.

use super::codegen::Codegen;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Stmt};

/// X-mask code for a function call. Returns `Some(code)` when the callee
/// body matches a supported simple pattern; `None` otherwise.
pub(super) fn call_fragment_x(cg: &Codegen, name: &str, args: &[Expr]) -> Option<String> {
    let arg_real = |arg: &Expr| cg.expr_is_real(arg);
    let idx = super::funcall::lookup::resolve_call(cg.flat, name, args, &arg_real)?;
    let f = &cg.flat.functions[idx];
    let rhs = single_return_rhs(f.body.as_ref())?;
    expr_x(cg, rhs, args, f.arity)
}

/// Unwrap Spanned/Block to find a single `Assign` to return slot 0 and
/// return its RHS expression.
fn single_return_rhs(stmt: &Stmt) -> Option<&Expr> {
    match stmt {
        Stmt::Spanned { inner, .. } => single_return_rhs(inner),
        Stmt::Block(ss) if ss.len() == 1 => single_return_rhs(&ss[0]),
        Stmt::Assign {
            lhs: Expr::Sig(0),
            rhs,
            nba: false,
        } => Some(rhs),
        _ => None,
    }
}

/// Compute the X-mask code for a function-body RHS expression, mapping
/// frame-slot references to call-site argument X masks.
fn expr_x(cg: &Codegen, e: &Expr, args: &[Expr], arity: usize) -> Option<String> {
    match e {
        Expr::Sig(sid) => {
            let k = *sid as usize;
            if k >= 1 && k <= arity {
                cg.fragment_x(args.get(k - 1)?)
            } else {
                None
            }
        }
        Expr::Lit(v) => Some(format!("{}{}", super::sv::lit_x_mask(v), cg.ty)),
        Expr::Signed(inner) => expr_x(cg, inner, args, arity),
        Expr::Un {
            op: UnOp::BNot,
            e: inner,
        } => expr_x(cg, inner, args, arity),
        Expr::Bin { op, l, r } => {
            let lx = expr_x(cg, l, args, arity)?;
            let rx = expr_x(cg, r, args, arity)?;
            let lv = value_code(cg, l, args, arity)?;
            let rv = value_code(cg, r, args, arity)?;
            match op {
                BinOp::BAnd => Some(format!(
                    "((({lx}) | ({rx})) & (({lv}) | ({lx})) & (({rv}) | ({rx})))"
                )),
                BinOp::BOr => Some(format!(
                    "((({lx}) | ({rx})) & !((({lv}) & !({lx}))) & !((({rv}) & !({rx}))))"
                )),
                BinOp::BXor => Some(format!("((({lx}) | ({rx})))")),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Value code for a function-body RHS subexpression, mapping frame-slot
/// references to call-site argument value code.
fn value_code(cg: &Codegen, e: &Expr, args: &[Expr], arity: usize) -> Option<String> {
    match e {
        Expr::Sig(sid) => {
            let k = *sid as usize;
            if k >= 1 && k <= arity {
                let arg = args.get(k - 1)?;
                Some(cg.gen_expr(arg))
            } else {
                None
            }
        }
        Expr::Lit(v) => Some(format!("{}{}", super::codegen::value_to_u128(v), cg.ty)),
        Expr::Signed(inner) => value_code(cg, inner, args, arity),
        Expr::Un {
            op: UnOp::BNot,
            e: inner,
        } => {
            let code = value_code(cg, inner, args, arity)?;
            Some(format!("!({code})"))
        }
        Expr::Bin { op, l, r } => {
            let lv = value_code(cg, l, args, arity)?;
            let rv = value_code(cg, r, args, arity)?;
            let op_str = match op {
                BinOp::BAnd => "&",
                BinOp::BOr => "|",
                BinOp::BXor => "^",
                _ => return None,
            };
            Some(format!("({lv}) {op_str} ({rv})"))
        }
        _ => None,
    }
}
