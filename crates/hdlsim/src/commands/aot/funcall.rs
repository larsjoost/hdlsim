//! Runtime function call support for AOT codegen.
//!
//! User-defined functions whose bodies stay within a simple subset (slot
//! assignments, if/else, blocks, returns — the same shape const-eval
//! accepts) are emitted as Rust methods on `Sim` and called directly from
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
use hdl_ir::{Expr, Stmt};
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
    written[0] = true;
    for slot in 1..=f.arity {
        written[slot] = true;
    }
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
        Stmt::If { cond, then, els } => {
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
            } else {
                written.clone_from_slice(&then_written);
            }
            true
        }
        Stmt::Assign { lhs, rhs, nba: false } => {
            let Expr::Sig(slot) = lhs else {
                return false;
            };
            let slot = *slot as usize;
            if slot >= f.slots.len() || !expr_ok(rhs, f, written) {
                return false;
            }
            written[slot] = true;
            true
        }
        Stmt::Return(e) => expr_ok(e, f, written),
        _ => false,
    }
}

/// Check that an expression only reads slots that have been written.
fn expr_ok(expr: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    match expr {
        Expr::Lit(_) => true,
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
    writeln!(cg.out, "    #[allow(unused_assignments)]")
        .expect("write to String is infallible");
    write!(cg.out, "    fn func{idx}(&self").expect("write to String is infallible");
    for i in 0..f.arity {
        write!(cg.out, ", arg{i}: {ty}").expect("write to String is infallible");
    }
    writeln!(cg.out, ") -> {ty} {{").expect("write to String is infallible");
    for slot in 0..f.slots.len() {
        if slot == 0 || slot > f.arity {
            writeln!(cg.out, "        let mut {}: {ty} = 0;", names[slot])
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
