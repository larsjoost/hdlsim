//! Const-eval for the narrow flat-function subset proven safe for AOT folding.

use std::collections::HashMap;

use crate::elab::FlatFunc;
use crate::ir::{ArgMode, Expr, FormalClass, Stmt};
use crate::value::Value;

use super::ce_impl;

/// Evaluate a flat function only when its frame and body need no runtime
/// dispatch, dynamic local storage, shape binding, real values, or width fitting.
pub fn const_eval_flat_function(f: &FlatFunc, argv: &[Value]) -> Option<Value> {
    if !supported_signature(f, argv) {
        return None;
    }
    let mut slots = vec![Value::x(f.ret_width)];
    slots.extend(argv.iter().cloned());
    slots.extend(
        f.slots
            .iter()
            .skip(f.arity + 1)
            .map(|width| Value::x(*width)),
    );
    eval_stmt(&f.body, &mut slots, &f.slots)?;
    let result = slots.first()?;
    exact_known(result, f.ret_width).then(|| result.clone())
}

fn supported_signature(f: &FlatFunc, argv: &[Value]) -> bool {
    f.ret_width > 0
        && f.slots.len() > f.arity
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

fn eval_stmt(stmt: &Stmt, slots: &mut Vec<Value>, widths: &[usize]) -> Option<bool> {
    match stmt {
        Stmt::Null => Some(false),
        Stmt::Spanned { inner, .. } => eval_stmt(inner, slots, widths),
        Stmt::Block(stmts) => eval_block(stmts, slots, widths),
        Stmt::If { cond, then, els } => eval_if(cond, then, els.as_deref(), slots, widths),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => eval_case(expr, items, default.as_deref(), *matching, slots, widths),
        Stmt::Assign {
            lhs: Expr::Sig(slot),
            rhs,
            nba: false,
        } => {
            assign_slot(rhs, slots, widths, *slot as usize)?;
            Some(false)
        }
        Stmt::Return(expr) => {
            assign_slot(expr, slots, widths, 0)?;
            Some(true)
        }
        _ => None,
    }
}

fn eval_block(stmts: &[Stmt], slots: &mut Vec<Value>, widths: &[usize]) -> Option<bool> {
    for stmt in stmts {
        if eval_stmt(stmt, slots, widths)? {
            return Some(true);
        }
    }
    Some(false)
}

fn eval_if(
    cond: &Expr,
    then: &Stmt,
    els: Option<&Stmt>,
    slots: &mut Vec<Value>,
    widths: &[usize],
) -> Option<bool> {
    if eval_condition(cond, slots)? {
        return eval_stmt(then, slots, widths);
    }
    match els {
        Some(stmt) => eval_stmt(stmt, slots, widths),
        None => Some(false),
    }
}

fn eval_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
    slots: &mut Vec<Value>,
    widths: &[usize],
) -> Option<bool> {
    if matching {
        return None;
    }
    let selector = eval_small(expr, slots)?;
    let mut selected = None;
    for (choices, body) in items {
        for choice in choices {
            let value = eval_small(choice, slots)?;
            if value.width() != selector.width() {
                return None;
            }
            if selected.is_none() && value == selector {
                selected = Some(body);
            }
        }
    }
    match selected.or(default) {
        Some(stmt) => eval_stmt(stmt, slots, widths),
        None => Some(false),
    }
}

fn eval_condition(expr: &Expr, slots: &mut Vec<Value>) -> Option<bool> {
    Some(eval_small(expr, slots)?.to_u64()? != 0)
}

fn eval_small(expr: &Expr, slots: &mut Vec<Value>) -> Option<Value> {
    let env = HashMap::new();
    let funcs = HashMap::new();
    let extras = HashMap::new();
    let value = ce_impl(expr, &env, &funcs, &extras, Some(slots))?;
    if !value.is_known() || value.real || value.width() == 0 || value.width() > 64 {
        return None;
    }
    Some(value)
}

fn assign_slot(expr: &Expr, slots: &mut Vec<Value>, widths: &[usize], slot: usize) -> Option<()> {
    let width = *widths.get(slot)?;
    let env = HashMap::new();
    let funcs = HashMap::new();
    let extras = HashMap::new();
    let value = ce_impl(expr, &env, &funcs, &extras, Some(slots))?;
    if !exact_known(&value, width) {
        return None;
    }
    *slots.get_mut(slot)? = value;
    Some(())
}
