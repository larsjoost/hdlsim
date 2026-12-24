//! Runtime function call support for AOT codegen.
//!
//! User-defined functions whose bodies stay within a simple subset (slot
//! assignments, literal part-select writes, if/else, plain case, blocks,
//! returns) are emitted as Rust
//! methods on `Sim` and called directly from
//! generated code, instead of falling back to the interpreter.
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
use hdl_ir::{Expr, SigId, Stmt};
use std::fmt::Write as _;

/// A function is AOT-runtime-compatible when its signature needs no
/// runtime dispatch (same restrictions as const-eval) and its body uses
/// only statements and expressions the AOT codegen can emit.
pub(super) fn supported_function(f: &FlatFunc) -> bool {
    supported_signature(f) && supported_body(&f.body, f)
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
        && f.slots.iter().all(|&w| w > 0 && w <= 64)
}

fn supported_body(stmt: &Stmt, f: &FlatFunc) -> bool {
    let mut written = vec![false; f.slots.len()];
    written[1..=f.arity].fill(true);
    body_ok(stmt, f, &mut written)
}

/// Check a function body statement, tracking which slots have been
/// definitely written. Reads of unwritten local slots are rejected (the
/// interpreter would produce X; AOT is 2-state and would produce 0).
fn body_ok(stmt: &Stmt, f: &FlatFunc, written: &mut [bool]) -> bool {
    match stmt {
        Stmt::Null => true,
        Stmt::Spanned { inner, .. } => body_ok(inner, f, written),
        Stmt::Block(stmts) => stmts.iter().all(|s| body_ok(s, f, written)),
        Stmt::If { cond, then, els } => if_ok(cond, then, els.as_deref(), f, written),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => case_ok(expr, items, default.as_deref(), *matching, f, written),
        Stmt::Assign {
            lhs,
            rhs,
            nba: false,
        } => assign_ok(lhs, rhs, f, written),
        Stmt::Return(e) => expr_ok(e, f, written),
        _ => false,
    }
}

fn assign_ok(lhs: &Expr, rhs: &Expr, f: &FlatFunc, written: &mut [bool]) -> bool {
    if !expr_ok(rhs, f, written) {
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
        Expr::Sel { e, msb, lsb } => partial_sel_ok(e, msb, lsb, f, written),
        Expr::Idx { e, i } => partial_idx_ok(e, i, f, written),
        _ => false,
    }
}

fn partial_sel_ok(e: &Expr, msb: &Expr, lsb: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    let Some(slot) = partial_slot(e, f, written) else {
        return false;
    };
    let (Some(msb), Some(lsb)) = (literal_bound(msb), literal_bound(lsb)) else {
        return false;
    };
    let Some(width) = msb
        .checked_sub(lsb)
        .and_then(|distance| distance.checked_add(1))
    else {
        return false;
    };
    lsb.checked_add(width)
        .is_some_and(|end| end <= f.slots[slot] as u128)
}

fn partial_idx_ok(e: &Expr, index: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    let Some(slot) = partial_slot(e, f, written) else {
        return false;
    };
    literal_bound(index).is_some_and(|index| index < f.slots[slot] as u128)
}

fn partial_slot(e: &Expr, f: &FlatFunc, written: &[bool]) -> Option<usize> {
    let Expr::Sig(slot) = e else {
        return None;
    };
    let slot = *slot as usize;
    (slot < f.slots.len() && written[slot]).then_some(slot)
}

fn literal_bound(expr: &Expr) -> Option<u128> {
    let Expr::Lit(value) = expr else {
        return None;
    };
    if !value.is_known() || value.real || value.width() > 64 {
        return None;
    }
    value.to_u64().map(u128::from)
}

fn if_ok(cond: &Expr, then: &Stmt, els: Option<&Stmt>, f: &FlatFunc, written: &mut [bool]) -> bool {
    if !expr_ok(cond, f, written) {
        return false;
    }
    let mut then_written = written.to_vec();
    if !body_ok(then, f, &mut then_written) {
        return false;
    }
    if let Some(e) = els {
        let mut els_written = written.to_vec();
        if !body_ok(e, f, &mut els_written) {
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
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
    f: &FlatFunc,
    written: &mut [bool],
) -> bool {
    if matching || !expr_ok(expr, f, written) {
        return false;
    }
    let width = func_expr_width(expr, &f.slots);
    if width == 0 || width > 64 || !case_choices_ok(items, width) {
        return false;
    }
    case_bodies_ok(items, default, f, written)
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
        if !merge_case_branch(body, f, written, &mut merged) {
            return false;
        }
    }
    if let Some(body) = default {
        if !merge_case_branch(body, f, written, &mut merged) {
            return false;
        }
    }
    written.clone_from_slice(&merged);
    true
}

fn merge_case_branch(body: &Stmt, f: &FlatFunc, written: &[bool], merged: &mut [bool]) -> bool {
    let mut branch = written.to_vec();
    if !body_ok(body, f, &mut branch) {
        return false;
    }
    for (merged, branch) in merged.iter_mut().zip(branch.iter()) {
        *merged &= *branch;
    }
    true
}

/// Check that an expression only reads slots that have been written.
fn expr_ok(expr: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    match expr {
        Expr::Lit(value) => !value.real,
        Expr::Sig(slot) => {
            let idx = *slot as usize;
            idx < f.slots.len() && written[idx]
        }
        Expr::Un { e, .. } => expr_ok(e, f, written),
        Expr::Bin { l, r, .. } => expr_ok(l, f, written) && expr_ok(r, f, written),
        Expr::Cond { c, t, e } => {
            expr_ok(c, f, written) && expr_ok(t, f, written) && expr_ok(e, f, written)
        }
        Expr::Signed(e) | Expr::Resize { e, .. } => expr_ok(e, f, written),
        Expr::Concat(parts) => parts.iter().all(|p| expr_ok(p, f, written)),
        Expr::Sel { e, msb, lsb } => {
            expr_ok(e, f, written) && expr_ok(msb, f, written) && expr_ok(lsb, f, written)
        }
        _ => false,
    }
}

/// Find the index of a supported function by name and arity.
pub(super) fn find_function(flat: &Flat, name: &str, arity: usize) -> Option<usize> {
    let mut matches = flat
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| f.name == name && f.arity == arity && supported_function(f));
    let (idx, _) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(idx)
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
        .filter(|(_, f)| supported_function(f))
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
    cg.emit_stmt(&f.body, 2);
    cg.func_slot_names = None;
    cg.func_slot_widths = None;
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
    let idx = sid as usize;
    if idx >= names.len() {
        return false;
    }
    writeln!(cg.out, "{pad}{} = {rhs_code};", names[idx]).expect("write to String is infallible");
    true
}

pub(super) fn slot_sel(
    cg: &mut Codegen,
    e: &Expr,
    msb: &Expr,
    lsb: &Expr,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    let Expr::Sig(slot) = e else {
        return false;
    };
    let (Some(msb), Some(lsb)) = (literal_bound(msb), literal_bound(lsb)) else {
        return false;
    };
    let Some(width) = msb
        .checked_sub(lsb)
        .and_then(|distance| distance.checked_add(1))
    else {
        return false;
    };
    emit_slot_write(cg, *slot, lsb, width, rhs_code, nba, pad)
}

pub(super) fn slot_idx(
    cg: &mut Codegen,
    e: &Expr,
    index: &Expr,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    let Expr::Sig(slot) = e else {
        return false;
    };
    let Some(index) = literal_bound(index) else {
        return false;
    };
    emit_slot_write(cg, *slot, index, 1, rhs_code, nba, pad)
}

fn emit_slot_write(
    cg: &mut Codegen,
    slot: SigId,
    offset: u128,
    width: u128,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    if nba {
        return false;
    }
    let Some(names) = cg.func_slot_names.clone() else {
        return false;
    };
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let index = slot as usize;
    let (Some(name), Some(slot_width)) = (names.get(index), widths.get(index)) else {
        return false;
    };
    if offset
        .checked_add(width)
        .is_none_or(|end| end > *slot_width as u128)
    {
        return false;
    }
    let ty = cg.ty;
    let mask = (1u128 << width) - 1;
    let shifted_mask = mask << offset;
    writeln!(
        cg.out,
        "{pad}{name} = ({name} & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {offset});"
    )
    .expect("write to String is infallible");
    true
}

/// In function-body context, emit a `return` statement.
/// Returns `None` outside function-body codegen.
pub(super) fn emit_func_return(cg: &mut Codegen, e: &Expr, pad: &str) -> bool {
    if cg.func_slot_names.is_none() {
        return false;
    }
    let code = cg.gen_expr(e);
    let ret = cg.func_slot_names.as_ref().expect("checked above")[0].clone();
    writeln!(cg.out, "{pad}{ret} = {code};").expect("write to String is infallible");
    writeln!(cg.out, "{pad}return {ret};").expect("write to String is infallible");
    true
}

/// Expression width in function-body context: `Expr::Sig(slot)` reads the
/// width from the function's slot table rather than `flat.signals`.
pub(super) fn func_expr_width(e: &Expr, widths: &[usize]) -> usize {
    match e {
        Expr::Lit(v) => v.width(),
        Expr::Sig(slot) => widths.get(*slot as usize).copied().unwrap_or(1).max(1),
        Expr::Signed(e) | Expr::Prev(e) => func_expr_width(e, widths),
        Expr::Rising(_) | Expr::Falling(_) => 1,
        Expr::Un { e, .. } => func_expr_width(e, widths),
        Expr::Bin { op, l, r } => {
            let wl = func_expr_width(l, widths);
            let wr = func_expr_width(r, widths);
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
        Expr::Cond { t, e, .. } => func_expr_width(t, widths).max(func_expr_width(e, widths)),
        Expr::ToInt(_) => 32,
        Expr::Resize { width, .. } => *width,
        Expr::Concat(parts) => parts.iter().map(|p| func_expr_width(p, widths)).sum(),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } | Expr::Stream { e, .. } => {
            func_expr_width(e, widths).max(1)
        }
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
            return func_expr_width(e, widths);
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
        match find_function(self.flat, name, args.len()) {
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
