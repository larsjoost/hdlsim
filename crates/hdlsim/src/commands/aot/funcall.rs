//! Runtime function call support for AOT codegen.
//!
//! User-defined functions whose bodies stay within a simple subset (slot
//! assignments, proven bit/part-select writes, if/else, plain case, blocks,
//! returns, and proven nested calls) are emitted as Rust methods on `Sim`
//! and called directly from generated code, instead of falling back to the interpreter.
//!
//! Slot layout in a `FlatFunc` body: slot 0 is the return value, slots
//! 1..=arity are the input arguments, slots arity+1.. are locals. When
//! generating a function body, `Codegen.func_slot_names` maps each slot id
//! to its Rust variable name so `Expr::Sig(slot)` reads/writes locals
//! rather than `self.sig[...]`.

use super::codegen::Codegen;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::ir::{ArgMode, FormalClass};
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, ShapeBind, SigId, Stmt};
use std::fmt::Write as _;

pub(super) mod wide;
pub(super) mod write;

/// A function is AOT-runtime-compatible when its signature needs no
/// runtime dispatch and its body uses only supported statements, expressions,
/// and calls to earlier functions or later leaf functions.
pub(super) fn supported_function(flat: &Flat, index: usize) -> bool {
    let Some(f) = flat.functions.get(index) else {
        return false;
    };
    supported_signature(f) && supported_body(Some((flat, index)), &f.body, f)
}

fn supported_leaf_function(f: &FlatFunc) -> bool {
    supported_signature(f) && supported_body(None, &f.body, f)
}

fn supported_signature(f: &FlatFunc) -> bool {
    f.ret_width > 0
        && f.slots.len() > f.arity
        && f.slots.first() == Some(&f.ret_width)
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
        && wide::slots_ok(f)
}

fn supported_body(flat: Option<(&Flat, usize)>, stmt: &Stmt, f: &FlatFunc) -> bool {
    let mut written = vec![false; f.slots.len()];
    written[1..=f.arity].fill(true);
    body_ok(flat, stmt, f, &mut written)
}

/// Check a function body statement, tracking which slots have been
/// definitely written. Reads of unwritten local slots are rejected (the
/// interpreter would produce X; AOT is 2-state and would produce 0).
fn body_ok(flat: Option<(&Flat, usize)>, stmt: &Stmt, f: &FlatFunc, written: &mut [bool]) -> bool {
    match stmt {
        Stmt::Null => true,
        Stmt::Spanned { inner, .. } => body_ok(flat, inner, f, written),
        Stmt::Block(stmts) => stmts.iter().all(|s| body_ok(flat, s, f, written)),
        Stmt::If { cond, then, els } => if_ok(flat, cond, then, els.as_deref(), f, written),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => case_ok(flat, expr, items, default.as_deref(), *matching, f, written),
        Stmt::Assign {
            lhs,
            rhs,
            nba: false,
        } => assign_ok(flat, lhs, rhs, f, written),
        Stmt::Return(e) => expr_ok(flat, e, f, written),
        _ => false,
    }
}

fn assign_ok(
    flat: Option<(&Flat, usize)>,
    lhs: &Expr,
    rhs: &Expr,
    f: &FlatFunc,
    written: &mut [bool],
) -> bool {
    if wide::has_wide_slots(f) && matches!(lhs, Expr::Sel { .. } | Expr::Idx { .. }) {
        return false;
    }
    if !expr_ok(flat, rhs, f, written) {
        return false;
    }
    match lhs {
        Expr::Sig(slot) => {
            let slot = *slot as usize;
            if slot >= f.slots.len() {
                return false;
            }
            written[slot] = true;
            true
        }
        Expr::Sel { e, msb, lsb } => write::partial_sel_ok(e, msb, lsb, f, written),
        Expr::Idx { e, i } => write::partial_idx_ok(e, i, f, written),
        _ => false,
    }
}

fn if_ok(
    flat: Option<(&Flat, usize)>,
    cond: &Expr,
    then: &Stmt,
    els: Option<&Stmt>,
    f: &FlatFunc,
    written: &mut [bool],
) -> bool {
    if !expr_ok(flat, cond, f, written) {
        return false;
    }
    let mut then_written = written.to_vec();
    if !body_ok(flat, then, f, &mut then_written) {
        return false;
    }
    if let Some(e) = els {
        let mut els_written = written.to_vec();
        if !body_ok(flat, e, f, &mut els_written) {
            return false;
        }
        for (w, (t, el)) in written
            .iter_mut()
            .zip(then_written.iter().zip(els_written.iter()))
        {
            *w = *t && *el;
        }
    }
    true
}

fn case_ok(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
    f: &FlatFunc,
    written: &mut [bool],
) -> bool {
    if matching || !expr_ok(flat, expr, f, written) {
        return false;
    }
    let width = func_expr_width(expr, &f.slots, flat);
    if width == 0 || width > 64 || !case_choices_ok(items, width) {
        return false;
    }
    case_bodies_ok(flat, items, default, f, written)
}

fn case_choices_ok(items: &[(Vec<Expr>, Stmt)], width: usize) -> bool {
    items.iter().all(|(choices, _)| {
        !choices.is_empty()
            && choices.iter().all(|choice| {
                let Expr::Lit(value) = choice else {
                    return false;
                };
                value.is_known() && !value.real && value.width() == width
            })
    })
}

fn case_bodies_ok(
    flat: Option<(&Flat, usize)>,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    f: &FlatFunc,
    written: &mut [bool],
) -> bool {
    let mut merged = if default.is_some() {
        vec![true; written.len()]
    } else {
        written.to_vec()
    };
    for (_, body) in items {
        if !merge_case_branch(flat, body, f, written, &mut merged) {
            return false;
        }
    }
    if let Some(body) = default {
        if !merge_case_branch(flat, body, f, written, &mut merged) {
            return false;
        }
    }
    written.clone_from_slice(&merged);
    true
}

fn merge_case_branch(
    flat: Option<(&Flat, usize)>,
    body: &Stmt,
    f: &FlatFunc,
    written: &[bool],
    merged: &mut [bool],
) -> bool {
    let mut branch = written.to_vec();
    if !body_ok(flat, body, f, &mut branch) {
        return false;
    }
    for (merged, branch) in merged.iter_mut().zip(branch.iter()) {
        *merged &= *branch;
    }
    true
}

/// Check that an expression only reads written slots and proven leaf calls.
fn expr_ok(flat: Option<(&Flat, usize)>, expr: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    if !wide::expr_ok(flat, expr, f) {
        return false;
    }
    match expr {
        Expr::Lit(value) => !value.real,
        Expr::Sig(slot) => {
            let idx = *slot as usize;
            idx < f.slots.len() && written[idx]
        }
        Expr::Un { e, .. } => expr_ok(flat, e, f, written),
        Expr::Bin { l, r, .. } => expr_ok(flat, l, f, written) && expr_ok(flat, r, f, written),
        Expr::Cond { c, t, e } => {
            expr_ok(flat, c, f, written)
                && expr_ok(flat, t, f, written)
                && expr_ok(flat, e, f, written)
        }
        Expr::Signed(e) | Expr::Resize { e, .. } => expr_ok(flat, e, f, written),
        Expr::Concat(parts) => parts.iter().all(|p| expr_ok(flat, p, f, written)),
        Expr::Sel { e, msb, lsb } => {
            expr_ok(flat, e, f, written)
                && expr_ok(flat, msb, f, written)
                && expr_ok(flat, lsb, f, written)
        }
        Expr::Call { name, args, shapes } => call_ok(flat, f, name, args, shapes, written),
        _ => false,
    }
}

fn call_ok(
    flat: Option<(&Flat, usize)>,
    caller: &FlatFunc,
    name: &str,
    args: &[Expr],
    shapes: &[ShapeBind],
    written: &[bool],
) -> bool {
    let Some((flat, caller_index)) = flat else {
        return false;
    };
    if !shapes.is_empty() {
        return false;
    }
    let Some(callee) = find_callee(flat, name, args.len(), caller_index) else {
        return false;
    };
    let f = &flat.functions[callee];
    args.iter().enumerate().all(|(index, arg)| {
        let Some(formal_width) = f.slots.get(index + 1).copied() else {
            return false;
        };
        let context = Some((flat, caller_index));
        let arg_width = func_expr_width(arg, &caller.slots, context);
        arg_width > 0 && arg_width <= formal_width && expr_ok(context, arg, caller, written)
    })
}

/// Find the index of a supported function by name and arity.
pub(super) fn find_function(flat: &Flat, name: &str, arity: usize) -> Option<usize> {
    let mut matches =
        flat.functions.iter().enumerate().filter(|(idx, f)| {
            f.name == name && f.arity == arity && supported_function(flat, *idx)
        });
    let (idx, _) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(idx)
}

fn find_callee(flat: &Flat, name: &str, arity: usize, caller: usize) -> Option<usize> {
    let mut matches = flat.functions.iter().enumerate().filter(|(idx, f)| {
        f.name == name && f.arity == arity && callee_supported(flat, *idx, f, caller)
    });
    let (idx, _) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(idx)
}

fn callee_supported(flat: &Flat, index: usize, f: &FlatFunc, caller: usize) -> bool {
    if index < caller {
        supported_function(flat, index)
    } else {
        supported_leaf_function(f)
    }
}

/// Check whether a call site is within the AOT runtime subset.
pub(super) fn check_call(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    let Some(idx) = find_function(flat, name, args.len()) else {
        return Err(format!("unsupported expr: function '{name}'"));
    };
    let f = &flat.functions[idx];
    for (i, arg) in args.iter().enumerate() {
        let formal_width = f.slots[i + 1];
        let arg_width = super::expr::expr_width(flat, arg);
        if arg_width == 0 || arg_width > formal_width || formal_width > 128 {
            return Err(format!("unsupported expr: function '{name}' arg {i} width"));
        }
        if formal_width > 64 && !wide::call_arg_ok(flat, arg) {
            return Err(format!(
                "unsupported expr: function '{name}' arg {i} expression"
            ));
        }
        super::check::check_expr(flat, arg)?;
    }
    Ok(())
}

/// Width of a supported function call result, for `expr_width`.
pub(super) fn call_width(flat: &Flat, name: &str, args: &[Expr]) -> Option<usize> {
    find_function(flat, name, args.len()).map(|idx| flat.functions[idx].ret_width.max(1))
}

/// Emit all supported function definitions as `impl Sim` methods.
pub(super) fn emit_functions(cg: &mut Codegen) {
    let indices: Vec<usize> = cg
        .flat
        .functions
        .iter()
        .enumerate()
        .filter(|(idx, _)| supported_function(cg.flat, *idx))
        .map(|(i, _)| i)
        .collect();
    for idx in indices {
        emit_function(cg, idx);
    }
}

fn emit_function(cg: &mut Codegen, idx: usize) {
    let f = &cg.flat.functions[idx];
    let ty = cg.ty;
    let names = slot_names(f);
    writeln!(cg.out, "impl Sim {{").expect("write to String is infallible");
    writeln!(cg.out, "    #[allow(unused_assignments)]").expect("write to String is infallible");
    write!(cg.out, "    fn func{idx}(&self").expect("write to String is infallible");
    for i in 0..f.arity {
        write!(cg.out, ", arg{i}: {ty}").expect("write to String is infallible");
    }
    writeln!(cg.out, ") -> {ty} {{").expect("write to String is infallible");
    for (slot, name) in names.iter().enumerate() {
        if slot == 0 || slot > f.arity {
            writeln!(cg.out, "        let mut {name}: {ty} = 0;")
                .expect("write to String is infallible");
        }
    }
    cg.func_slot_names = Some(names.clone());
    cg.func_slot_widths = Some(f.slots.clone());
    cg.func_call_index = Some(idx);
    cg.emit_stmt(&f.body, 2);
    cg.func_slot_names = None;
    cg.func_slot_widths = None;
    cg.func_call_index = None;
    writeln!(cg.out, "        {}", names[0]).expect("write to String is infallible");
    writeln!(cg.out, "    }}").expect("write to String is infallible");
    writeln!(cg.out, "}}").expect("write to String is infallible");
    writeln!(cg.out).expect("write to String is infallible");
}

/// Map each slot to a Rust variable name: slot 0 → `ret`, arguments →
/// `arg{i}`, locals → `slot{n}`.
fn slot_names(f: &FlatFunc) -> Vec<String> {
    (0..f.slots.len())
        .map(|slot| {
            if slot == 0 {
                "ret".to_string()
            } else if slot <= f.arity {
                format!("arg{}", slot - 1)
            } else {
                format!("slot{slot}")
            }
        })
        .collect()
}

/// Generate a call to a supported function, masking each argument to its
/// formal width.
pub(super) fn gen_call(cg: &Codegen, idx: usize, args: &[Expr]) -> String {
    let f = &cg.flat.functions[idx];
    let mut call = format!("self.func{idx}(");
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            call.push_str(", ");
        }
        let code = cg.gen_expr(arg);
        let formal_width = f.slots[i + 1];
        if formal_width < 128 {
            let mask = (1u128 << formal_width) - 1;
            call.push_str(&format!("(({code}) & {mask})"));
        } else {
            call.push_str(&code);
        }
    }
    call.push(')');
    call
}

/// In function-body context, resolve `Expr::Sig(slot)` to a local
/// variable name. Returns `None` outside function-body codegen.
pub(super) fn gen_slot_ref(cg: &Codegen, sid: SigId) -> Option<String> {
    let names = cg.func_slot_names.as_ref()?;
    let idx = sid as usize;
    Some(
        names
            .get(idx)
            .cloned()
            .unwrap_or_else(|| format!("0{}", cg.ty)),
    )
}

/// In function-body context, emit an assignment to a slot local.
/// Returns `None` outside function-body codegen or for non-slot LHS.
pub(super) fn emit_slot_assign(cg: &mut Codegen, sid: SigId, rhs_code: &str, pad: &str) -> bool {
    let Some(names) = cg.func_slot_names.clone() else {
        return false;
    };
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let idx = sid as usize;
    if idx >= names.len() {
        return false;
    }
    let Some(width) = widths.get(idx) else {
        return false;
    };
    let rhs_code = super::expr::mask_width(cg.ty, rhs_code.to_string(), *width);
    writeln!(cg.out, "{pad}{} = {rhs_code};", names[idx]).expect("write to String is infallible");
    true
}

/// In function-body context, emit a `return` statement.
/// Returns `None` outside function-body codegen.
pub(super) fn emit_func_return(cg: &mut Codegen, e: &Expr, pad: &str) -> bool {
    if cg.func_slot_names.is_none() {
        return false;
    }
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let Some(width) = widths.first() else {
        return false;
    };
    let code = cg.gen_expr(e);
    let code = super::expr::mask_width(cg.ty, code, *width);
    let ret = cg.func_slot_names.as_ref().expect("checked above")[0].clone();
    writeln!(cg.out, "{pad}{ret} = {code};").expect("write to String is infallible");
    writeln!(cg.out, "{pad}return {ret};").expect("write to String is infallible");
    true
}

/// Expression width in function-body context: `Expr::Sig(slot)` reads the
/// width from the function's slot table rather than `flat.signals`.
pub(super) fn func_expr_width(e: &Expr, widths: &[usize], flat: Option<(&Flat, usize)>) -> usize {
    match e {
        Expr::Lit(v) => v.width(),
        Expr::Sig(slot) => widths.get(*slot as usize).copied().unwrap_or(1).max(1),
        Expr::Signed(e) | Expr::Prev(e) => func_expr_width(e, widths, flat),
        Expr::Rising(_) | Expr::Falling(_) => 1,
        Expr::Un { e, .. } => func_expr_width(e, widths, flat),
        Expr::Bin { op, l, r } => {
            let wl = func_expr_width(l, widths, flat);
            let wr = func_expr_width(r, widths, flat);
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                wl.max(1)
            } else if *op == BinOp::Mul {
                wl.saturating_add(wr).saturating_add(1).max(1)
            } else {
                wl.max(wr).max(1)
            }
        }
        Expr::Cond { t, e, .. } => {
            func_expr_width(t, widths, flat).max(func_expr_width(e, widths, flat))
        }
        Expr::ToInt(_) => 32,
        Expr::Resize { width, .. } => *width,
        Expr::Concat(parts) => parts.iter().map(|p| func_expr_width(p, widths, flat)).sum(),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } | Expr::Stream { e, .. } => {
            func_expr_width(e, widths, flat).max(1)
        }
        Expr::Call { name, args, .. } => flat
            .and_then(|(flat, caller)| {
                find_callee(flat, name, args.len(), caller)
                    .map(|idx| flat.functions[idx].ret_width.max(1))
            })
            .unwrap_or(64),
        _ => 64,
    }
}

/// Expression signedness in function-body context: slot references are
/// locals and treated as unsigned in the AOT function subset.
fn func_expr_signed(e: &Expr) -> bool {
    match e {
        Expr::Signed(_) => true,
        Expr::Sig(_) => false,
        Expr::Un { e, .. } => func_expr_signed(e),
        Expr::Bin { op, l, r } => {
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                func_expr_signed(l)
            } else {
                func_expr_signed(l) && func_expr_signed(r)
            }
        }
        Expr::Resize { signed, e, .. } => *signed || func_expr_signed(e),
        Expr::Stream { e, .. } => func_expr_signed(e),
        _ => false,
    }
}

impl Codegen<'_> {
    /// Compute the bit width of an expression for masking purposes.
    /// In function-body context, `Expr::Sig(slot)` widths come from the
    /// function's slot widths rather than `flat.signals`.
    pub fn expr_width(&self, e: &Expr) -> usize {
        if let Some(widths) = &self.func_slot_widths {
            let context = self.func_call_index.map(|caller| (self.flat, caller));
            return func_expr_width(e, widths, context);
        }
        super::expr::expr_width(self.flat, e)
    }

    /// Signedness of an expression. In function-body context, slot
    /// references are locals (treated as unsigned in the AOT subset)
    /// rather than global signals.
    pub fn expr_signed(&self, e: &Expr) -> bool {
        if self.func_slot_widths.is_some() {
            return func_expr_signed(e);
        }
        super::check::expr_signed(self.flat, e)
    }

    /// Generate a signal reference, handling function-body slot context.
    pub fn gen_sig_ref(&self, sid: SigId) -> String {
        let ty = self.ty;
        if let Some(code) = gen_slot_ref(self, sid) {
            return code;
        }
        if super::wide::is_wide(self.flat, sid) {
            return format!("0{ty}");
        }
        format!("self.sig[{sid}]")
    }

    /// Generate a user function call, or `0{ty}` when unsupported.
    pub fn gen_user_call(&self, name: &str, args: &[Expr]) -> String {
        let callee = if let Some(caller) = self.func_call_index {
            find_callee(self.flat, name, args.len(), caller)
        } else {
            find_function(self.flat, name, args.len())
        };
        match callee {
            Some(idx) => gen_call(self, idx, args),
            None => format!("0{}", self.ty),
        }
    }
}

/// Fallback check for expressions not matching any explicit `check_expr`
/// arm: user function calls go through `check_call`, everything else
/// through the `ToString` check.
pub(super) fn check_fallback(flat: &Flat, e: &Expr) -> Result<(), String> {
    if let Expr::Call { name, args, .. } = e {
        return check_call(flat, name, args);
    }
    super::tostring::check(flat, e)
}
