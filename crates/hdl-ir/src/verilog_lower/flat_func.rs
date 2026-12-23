//! Const-eval for the narrow flat-function subset proven safe for AOT folding.

use std::collections::HashMap;

use crate::elab::FlatFunc;
use crate::ir::{ArgMode, Expr, FormalClass, Stmt};
use crate::value::Value;

use super::ce_impl;

/// Evaluate a flat function only when its frame and body need no runtime
/// dispatch, local storage, shape binding, real values, or width fitting.
pub fn const_eval_flat_function(f: &FlatFunc, argv: &[Value]) -> Option<Value> {
    if !supported_signature(f, argv) {
        return None;
    }
    let mut slots = vec![Value::x(f.ret_width)];
    slots.extend(argv.iter().cloned());
    eval_stmt(&f.body, &mut slots, f.ret_width)?;
    let result = slots.first()?;
    exact_known(result, f.ret_width).then(|| result.clone())
}

fn supported_signature(f: &FlatFunc, argv: &[Value]) -> bool {
    f.ret_width > 0
        && f.slots.len() == f.arity + 1
        && f.slots.first() == Some(&f.ret_width)
        && argv.len() == f.arity
        && f.ret_ty.is_empty()
        && f.formal_types.iter().all(String::is_empty)
        && f.arg_real_ranges.is_empty()
        && f.local_real_ranges.is_empty()
        && f.defaults.is_empty()
        && f.hidden.is_empty()
        && f.dyn_locals.is_empty()
        && f.uplevel.is_empty()
        && f.modes.iter().all(|mode| *mode == ArgMode::In)
        && f.classes
            .iter()
            .all(|class| *class == FormalClass::Constant)
        && argv
            .iter()
            .zip(f.slots.iter().skip(1))
            .all(|(value, width)| exact_known(value, *width))
}

fn exact_known(value: &Value, width: usize) -> bool {
    value.is_known() && !value.real && value.width() == width
}

fn eval_stmt(stmt: &Stmt, slots: &mut Vec<Value>, ret_width: usize) -> Option<bool> {
    match stmt {
        Stmt::Null => Some(false),
        Stmt::Spanned { inner, .. } => eval_stmt(inner, slots, ret_width),
        Stmt::Block(stmts) => eval_block(stmts, slots, ret_width),
        Stmt::Assign {
            lhs,
            rhs,
            nba: false,
        } if is_return_slot(lhs) => {
            assign_return(rhs, slots, ret_width)?;
            Some(false)
        }
        Stmt::Return(expr) => {
            assign_return(expr, slots, ret_width)?;
            Some(true)
        }
        _ => None,
    }
}

fn eval_block(stmts: &[Stmt], slots: &mut Vec<Value>, ret_width: usize) -> Option<bool> {
    for stmt in stmts {
        if eval_stmt(stmt, slots, ret_width)? {
            return Some(true);
        }
    }
    Some(false)
}

fn is_return_slot(expr: &Expr) -> bool {
    matches!(expr, Expr::Sig(slot) if *slot == 0)
}

fn assign_return(expr: &Expr, slots: &mut Vec<Value>, ret_width: usize) -> Option<()> {
    let env = HashMap::new();
    let funcs = HashMap::new();
    let extras = HashMap::new();
    let value = ce_impl(expr, &env, &funcs, &extras, Some(slots))?;
    if !exact_known(&value, ret_width) {
        return None;
    }
    *slots.first_mut()? = value;
    Some(())
}
