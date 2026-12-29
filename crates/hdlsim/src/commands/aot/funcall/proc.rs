//! Procedure call support for AOT codegen.
//!
//! Process-local procedures are lowered as `FlatFunc` entries (same table
//! as functions). They are called via `Stmt::SysCall` (statements, not
//! nested expressions), so `&self` methods are safe for the minimal subset:
//! all-In constant formals, read-only uplevel, no copy-back. Out/inout
//! copy-back and write uplevel need `&mut self` and stay out of the subset
//! (Phase 2.7.4/2.7.5).

use super::super::codegen::Codegen;
use super::super::real;
use super::check;
use super::lookup;
use super::supported_procedure;
use super::{read_only_uplevel_pairs, read_only_uplevel_slots, slot_names};
use hdl_ir::{Expr, ShapeBind, SigId};
use std::fmt::Write as _;

/// Collect the set of FlatFunc indices that are called as procedures
/// (via Stmt::SysCall) anywhere in the design.
fn collect_procedure_indices(cg: &Codegen) -> Vec<usize> {
    let mut indices = std::collections::BTreeSet::new();
    for proc in &cg.flat.procs {
        collect_proc_calls(&proc.body, cg, &mut indices);
    }
    indices.into_iter().collect()
}

fn collect_proc_calls(
    stmt: &hdl_ir::Stmt,
    cg: &Codegen,
    indices: &mut std::collections::BTreeSet<usize>,
) {
    use hdl_ir::Stmt;
    match stmt {
        Stmt::Spanned { inner, .. } => collect_proc_calls(inner, cg, indices),
        Stmt::Block(ss) => {
            for s in ss {
                collect_proc_calls(s, cg, indices);
            }
        }
        Stmt::SysCall { name, args, .. } => {
            let arg_real = |arg: &Expr| real::expr_is_real(cg.flat, arg);
            if let Some(idx) = lookup::resolve_call(cg.flat, name, args, &arg_real) {
                if supported_procedure(cg.flat, idx) {
                    indices.insert(idx);
                }
            }
        }
        Stmt::If { then, els, .. } => {
            collect_proc_calls(then, cg, indices);
            if let Some(e) = els {
                collect_proc_calls(e, cg, indices);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                collect_proc_calls(body, cg, indices);
            }
            if let Some(d) = default {
                collect_proc_calls(d, cg, indices);
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            collect_proc_calls(init, cg, indices);
            collect_proc_calls(step, cg, indices);
            collect_proc_calls(body, cg, indices);
        }
        Stmt::Repeat { body, .. } | Stmt::Wait { body, .. } | Stmt::Delay { stmt: body, .. } => {
            collect_proc_calls(body, cg, indices);
        }
        _ => {}
    }
}

/// Emit all supported procedure definitions as `impl Sim` methods.
pub(in super::super) fn emit_procedures(cg: &mut Codegen) {
    for idx in collect_procedure_indices(cg) {
        emit_procedure(cg, idx);
    }
}

fn emit_procedure(cg: &mut Codegen, idx: usize) {
    let f = &cg.flat.functions[idx];
    let ty = cg.ty;
    let names = slot_names(cg.flat, f);
    let hidden = check::hidden_slot_ids(f);
    let uplevel = read_only_uplevel_slots(cg.flat, f);
    writeln!(cg.out, "impl Sim {{").expect("write to String is infallible");
    writeln!(cg.out, "    #[allow(unused_assignments)]").expect("write to String is infallible");
    write!(cg.out, "    fn proc{idx}(&self").expect("write to String is infallible");
    for i in 0..f.arity {
        write!(cg.out, ", arg{i}: {ty}").expect("write to String is infallible");
    }
    for &sid in &hidden {
        write!(cg.out, ", {}: {ty}", names[sid as usize]).expect("write to String is infallible");
    }
    for &sid in &uplevel {
        write!(cg.out, ", {}: {ty}", names[sid as usize]).expect("write to String is infallible");
    }
    writeln!(cg.out, ") {{").expect("write to String is infallible");
    for (slot, name) in names.iter().enumerate() {
        if slot > f.arity
            && !hidden.contains(&(slot as SigId))
            && !uplevel.contains(&(slot as SigId))
        {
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
    writeln!(cg.out, "    }}").expect("write to String is infallible");
    writeln!(cg.out, "}}").expect("write to String is infallible");
    writeln!(cg.out).expect("write to String is infallible");
}

/// Generate a procedure call statement. Same argument processing as
/// `gen_call` but calls `self.proc{idx}` (returns `()`) instead of
/// `self.func{idx}` (returns `{ty}`).
pub(in super::super) fn gen_proc_call(
    cg: &Codegen,
    idx: usize,
    args: &[Expr],
    shapes: &[ShapeBind],
) -> String {
    let f = &cg.flat.functions[idx];
    let mut call = format!("self.proc{idx}(");
    let mut first = true;
    for i in 0..f.arity {
        if !first {
            call.push_str(", ");
        }
        first = false;
        let code = match args.get(i) {
            Some(arg) => cg.gen_expr(arg),
            None => super::default_seed(f.defaults.get(i)),
        };
        if check::is_shape_bound(f, i) {
            call.push_str(&code);
            continue;
        }
        let formal_width = f.slots[i + 1];
        if formal_width < 128 {
            let mask = (1u128 << formal_width) - 1;
            call.push_str(&format!("(({code}) & {mask})"));
        } else {
            call.push_str(&code);
        }
    }
    for (_, expr) in super::hidden_slot_values(f, shapes) {
        call.push_str(", ");
        call.push_str(&cg.gen_expr(&expr));
    }
    for &(_, enclosing) in &read_only_uplevel_pairs(cg.flat, f) {
        call.push_str(", ");
        call.push_str(&format!("self.sig[{enclosing}]"));
    }
    call.push(')');
    format!("self.call_guard(|| {call})")
}
