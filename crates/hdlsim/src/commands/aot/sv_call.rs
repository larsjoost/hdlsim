//! X-mask propagation through function calls in 4-state mode.
//!
//! Supports simple function bodies — a single assignment to the return
//! slot whose RHS is a formal, literal, unary op on a formal, bitwise
//! op on formals/literals, or a nested call with the same shape. For
//! these, the output X mask is computed exactly from the call-site
//! arguments. All other function shapes return `None`.

use super::codegen::Codegen;
use hdl_ir::elab::FlatFunc;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Stmt};

#[derive(Clone)]
struct Frame {
    args: Vec<Expr>,
    slots: Vec<usize>,
    arity: usize,
    caller: usize,
}

impl Frame {
    fn new(f: &FlatFunc, args: &[Expr], caller: usize) -> Self {
        Self {
            args: args.to_vec(),
            slots: f.slots.clone(),
            arity: f.arity,
            caller,
        }
    }
}

/// X-mask code for a function call. Returns `Some(code)` when the callee
/// body matches a supported simple pattern; `None` otherwise.
pub(super) fn call_fragment_x(cg: &Codegen, name: &str, args: &[Expr]) -> Option<String> {
    let idx = resolve(cg, cg.func_call_index, name, args)?;
    let f = cg.flat.functions.get(idx)?;
    let rhs = single_return_rhs(f.body.as_ref())?;
    let frames = vec![Frame::new(f, args, idx)];
    expr_x(cg, rhs, &frames)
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

fn resolve(cg: &Codegen, caller: Option<usize>, name: &str, args: &[Expr]) -> Option<usize> {
    let arg_real = |arg: &Expr| {
        if let Some(idx) = caller {
            let f = &cg.flat.functions[idx];
            super::funcall::real::expr_is_real(Some((cg.flat, idx)), f, arg)
        } else {
            super::real::expr_is_real(cg.flat, arg)
        }
    };
    match caller {
        Some(idx) => super::funcall::lookup::resolve_callee(cg.flat, name, args, &arg_real, idx),
        None => super::funcall::lookup::resolve_call(cg.flat, name, args, &arg_real),
    }
}

fn nested_call<'a>(
    cg: &'a Codegen,
    frames: &[Frame],
    name: &str,
    args: &[Expr],
) -> Option<(Vec<Frame>, &'a Expr)> {
    let current = frames.last()?;
    if frames.len() >= cg.flat.functions.len() {
        return None;
    }
    let idx = resolve(cg, Some(current.caller), name, args)?;
    let f = cg.flat.functions.get(idx)?;
    let rhs = single_return_rhs(f.body.as_ref())?;
    let mut nested = frames.to_vec();
    nested.push(Frame::new(f, args, idx));
    Some((nested, rhs))
}

fn mask_formal(cg: &Codegen, code: &str, width: usize) -> String {
    let ty = cg.ty;
    if width >= 128 {
        return code.to_string();
    }
    let mask = (1u128 << width) - 1;
    format!("(({code}) & {mask}{ty})")
}

fn formal_x(cg: &Codegen, frames: &[Frame], sid: u32) -> Option<String> {
    let frame = frames.last()?;
    let k = sid as usize;
    if k == 0 || k > frame.arity {
        return None;
    }
    let arg = frame.args.get(k - 1)?;
    let parent = &frames[..frames.len() - 1];
    let x = if parent.is_empty() {
        cg.fragment_x(arg)?
    } else {
        expr_x(cg, arg, parent)?
    };
    let width = frame.slots.get(k).copied()?;
    Some(mask_formal(cg, &x, width))
}

/// Compute the X-mask code for a function-body RHS expression, mapping
/// frame-slot references through the active call chain.
fn expr_x(cg: &Codegen, e: &Expr, frames: &[Frame]) -> Option<String> {
    match e {
        Expr::Sig(sid) => formal_x(cg, frames, *sid),
        Expr::Lit(v) => Some(format!("{}{}", super::sv::lit_x_mask(v), cg.ty)),
        Expr::Signed(inner) => expr_x(cg, inner, frames),
        Expr::Un {
            op: UnOp::BNot,
            e: inner,
        } => expr_x(cg, inner, frames),
        Expr::Call { name, args, .. } => {
            let (nested, rhs) = nested_call(cg, frames, name, args)?;
            expr_x(cg, rhs, &nested)
        }
        Expr::Bin { op, l, r } => {
            let lx = expr_x(cg, l, frames)?;
            let rx = expr_x(cg, r, frames)?;
            let lv = value_code(cg, l, frames)?;
            let rv = value_code(cg, r, frames)?;
            bitwise_x(*op, &lx, &rx, &lv, &rv)
        }
        _ => None,
    }
}

fn bitwise_x(op: BinOp, lx: &str, rx: &str, lv: &str, rv: &str) -> Option<String> {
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

fn formal_value(cg: &Codegen, frames: &[Frame], sid: u32) -> Option<String> {
    let frame = frames.last()?;
    let k = sid as usize;
    if k == 0 || k > frame.arity {
        return None;
    }
    let arg = frame.args.get(k - 1)?;
    let parent = &frames[..frames.len() - 1];
    let value = if parent.is_empty() {
        cg.gen_expr(arg)
    } else {
        value_code(cg, arg, parent)?
    };
    let width = frame.slots.get(k).copied()?;
    Some(mask_formal(cg, &value, width))
}

/// Value code for a function-body RHS subexpression, mapping frame-slot
/// references through the active call chain.
fn value_code(cg: &Codegen, e: &Expr, frames: &[Frame]) -> Option<String> {
    match e {
        Expr::Sig(sid) => formal_value(cg, frames, *sid),
        Expr::Lit(v) => Some(format!("{}{}", super::codegen::value_to_u128(v), cg.ty)),
        Expr::Signed(inner) => value_code(cg, inner, frames),
        Expr::Un {
            op: UnOp::BNot,
            e: inner,
        } => {
            let code = value_code(cg, inner, frames)?;
            Some(format!("!({code})"))
        }
        Expr::Call { name, args, .. } => {
            let (nested, rhs) = nested_call(cg, frames, name, args)?;
            value_code(cg, rhs, &nested)
        }
        Expr::Bin { op, l, r } => {
            let lv = value_code(cg, l, frames)?;
            let rv = value_code(cg, r, frames)?;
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
