//! Procedure call support for AOT codegen.
//!
//! Process-local procedures are lowered as `FlatFunc` entries (same table
//! as functions). They are called via `Stmt::SysCall` (statements, not
//! nested expressions), so `&self` methods are safe. Write-back for
//! out/inout formals and write-uplevel slots uses the tuple-return
//! pattern: the method returns final values, the call site writes them
//! back. Signal-class formals and real-typed uplevel stay out of the
//! subset (Phase 2.7.4/2.7.5).

use super::super::codegen::Codegen;
use super::super::real;
use super::check;
use super::lookup;
use super::supported_procedure;
use hdl_ir::{ArgMode, Expr, ShapeBind, SigId};
use std::fmt::Write as _;

/// Indices of formals with `Out` or `Inout` mode — these need copy-back
/// at the call site. Returns (formal_index, slot_id) pairs.
fn copyback_formals(f: &hdl_ir::elab::FlatFunc) -> Vec<(usize, SigId)> {
    f.modes
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m, ArgMode::Out | ArgMode::Inout))
        .map(|(i, _)| (i, (i + 1) as SigId))
        .collect()
}

/// Uplevel shadow slots written in the body. Procedures write them back via
/// tuple return; functions use mutable frame parameters. Returns pairs
/// (shadow_slot, enclosing_slot), sorted by shadow.
pub(super) fn write_uplevel_slots(cg: &Codegen, f: &hdl_ir::elab::FlatFunc) -> Vec<(SigId, SigId)> {
    let ro = super::uplevel::read_only_uplevel(cg.flat, f);
    let ro_set: std::collections::BTreeSet<SigId> = ro.iter().map(|&(shadow, _)| shadow).collect();
    let mut slots: Vec<(SigId, SigId)> = f
        .uplevel
        .iter()
        .filter(|&&(shadow, _)| !ro_set.contains(&shadow))
        .copied()
        .collect();
    slots.sort_by_key(|&(shadow, _)| shadow);
    slots
}

/// All uplevel shadow slot IDs (read-only + write), sorted. Procedures
/// pass ALL uplevel slots as extra params (unlike functions which only
/// pass read-only ones).
fn all_uplevel_slots(f: &hdl_ir::elab::FlatFunc) -> Vec<SigId> {
    let mut slots: Vec<SigId> = f.uplevel.iter().map(|&(shadow, _)| shadow).collect();
    slots.sort_unstable();
    slots
}

/// All uplevel (shadow, enclosing) pairs, sorted by shadow slot.
fn all_uplevel_pairs(f: &hdl_ir::elab::FlatFunc) -> Vec<(SigId, SigId)> {
    let mut pairs = f.uplevel.clone();
    pairs.sort_by_key(|&(shadow, _)| shadow);
    pairs
}

/// Procedure-specific slot names: ALL uplevel slots get `uplevel{slot}`
/// names (not just read-only ones like `slot_names`).
fn proc_slot_names(_cg: &Codegen, f: &hdl_ir::elab::FlatFunc) -> Vec<String> {
    let hidden = check::hidden_slot_ids(f);
    let uplevel = all_uplevel_slots(f);
    (0..f.slots.len())
        .map(|slot| {
            if slot == 0 {
                "ret".to_string()
            } else if slot <= f.arity {
                format!("arg{}", slot - 1)
            } else if hidden.contains(&(slot as SigId)) {
                format!("shape{slot}")
            } else if uplevel.contains(&(slot as SigId)) {
                format!("uplevel{slot}")
            } else {
                format!("slot{slot}")
            }
        })
        .collect()
}

/// Collect the set of FlatFunc indices called as procedures via
/// Stmt::SysCall anywhere in the design.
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
    let names = proc_slot_names(cg, f);
    let hidden = check::hidden_slot_ids(f);
    let uplevel = all_uplevel_slots(f);
    let copyback = copyback_formals(f);
    let write_up = write_uplevel_slots(cg, f);
    let total_returns = copyback.len() + write_up.len();

    writeln!(cg.out, "impl Sim {{").expect("write to String is infallible");
    writeln!(cg.out, "    #[allow(unused_assignments)]").expect("write to String is infallible");
    emit_proc_signature(
        cg,
        idx,
        f,
        &names,
        &hidden,
        &uplevel,
        &copyback,
        &write_up,
        total_returns,
    );
    emit_proc_locals(cg, f, &names, &hidden, &uplevel);
    cg.func_slot_names = Some(names.clone());
    cg.func_slot_widths = Some(f.slots.clone());
    cg.func_call_index = Some(idx);
    cg.emit_stmt(&f.body, 2);
    cg.func_slot_names = None;
    cg.func_slot_widths = None;
    cg.func_call_index = None;
    if total_returns > 0 {
        let mut vals: Vec<String> = copyback
            .iter()
            .map(|&(_, sid)| names[sid as usize].clone())
            .collect();
        for &(shadow, _) in &write_up {
            vals.push(names[shadow as usize].clone());
        }
        writeln!(cg.out, "        ({})", vals.join(", ")).expect("write to String is infallible");
    }
    writeln!(cg.out, "    }}").expect("write to String is infallible");
    writeln!(cg.out, "}}").expect("write to String is infallible");
    writeln!(cg.out).expect("write to String is infallible");
}

#[allow(clippy::too_many_arguments)]
fn emit_proc_signature(
    cg: &mut Codegen,
    idx: usize,
    f: &hdl_ir::elab::FlatFunc,
    names: &[String],
    hidden: &[SigId],
    uplevel: &[SigId],
    copyback: &[(usize, SigId)],
    write_up: &[(SigId, SigId)],
    total_returns: usize,
) {
    let ty = cg.ty;
    write!(cg.out, "    fn proc{idx}(&self").expect("write to String is infallible");
    for i in 0..f.arity {
        if copyback.iter().any(|&(fi, _)| fi == i) {
            write!(cg.out, ", mut arg{i}: {ty}").expect("write to String is infallible");
        } else {
            write!(cg.out, ", arg{i}: {ty}").expect("write to String is infallible");
        }
    }
    for &sid in hidden {
        write!(cg.out, ", {}: {ty}", names[sid as usize]).expect("write to String is infallible");
    }
    for &sid in uplevel {
        let is_write = write_up.iter().any(|&(shadow, _)| shadow == sid);
        if is_write {
            write!(cg.out, ", mut {}: {ty}", names[sid as usize])
                .expect("write to String is infallible");
        } else {
            write!(cg.out, ", {}: {ty}", names[sid as usize])
                .expect("write to String is infallible");
        }
    }
    if total_returns == 0 {
        writeln!(cg.out, ") {{").expect("write to String is infallible");
    } else {
        let ret_tys: Vec<&str> = (0..total_returns).map(|_| ty).collect();
        writeln!(cg.out, ") -> ({}) {{", ret_tys.join(", "))
            .expect("write to String is infallible");
    }
}

fn emit_proc_locals(
    cg: &mut Codegen,
    f: &hdl_ir::elab::FlatFunc,
    names: &[String],
    hidden: &[SigId],
    uplevel: &[SigId],
) {
    let ty = cg.ty;
    for (slot, name) in names.iter().enumerate() {
        if slot > f.arity
            && !hidden.contains(&(slot as SigId))
            && !uplevel.contains(&(slot as SigId))
        {
            writeln!(cg.out, "        let mut {name}: {ty} = 0;")
                .expect("write to String is infallible");
        }
    }
}

/// Emit a procedure call statement, including out/inout copy-back and
/// write-uplevel write-back. Both use the tuple-return pattern.
pub(in super::super) fn emit_proc_call(
    cg: &mut Codegen,
    idx: usize,
    args: &[Expr],
    shapes: &[ShapeBind],
    pad: &str,
) {
    let f = &cg.flat.functions[idx];
    let copyback = copyback_formals(f);
    let write_up = write_uplevel_slots(cg, f);
    let guarded = build_proc_call_string(cg, idx, f, args, shapes);

    if copyback.is_empty() && write_up.is_empty() {
        writeln!(cg.out, "{pad}{guarded};").expect("write to String is infallible");
        return;
    }
    emit_return_writeback(cg, args, &copyback, &write_up, &guarded, pad);
}

fn build_proc_call_string(
    cg: &Codegen,
    idx: usize,
    f: &hdl_ir::elab::FlatFunc,
    args: &[Expr],
    shapes: &[ShapeBind],
) -> String {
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
    for &(shadow, enclosing) in &all_uplevel_pairs(f) {
        let _ = shadow;
        call.push_str(", ");
        call.push_str(&format!("self.sig[{enclosing}]"));
    }
    call.push(')');
    format!("self.call_guard(|| {call})")
}

fn emit_return_writeback(
    cg: &mut Codegen,
    args: &[Expr],
    copyback: &[(usize, SigId)],
    write_up: &[(SigId, SigId)],
    guarded: &str,
    pad: &str,
) {
    let total = copyback.len() + write_up.len();
    let bindings: Vec<String> = (0..total).map(|i| format!("cb{i}")).collect();
    writeln!(cg.out, "{pad}let ({}) = {guarded};", bindings.join(", "))
        .expect("write to String is infallible");

    // Out/inout formal copy-back: write to the actual argument's signal.
    for (i, &(formal_idx, _)) in copyback.iter().enumerate() {
        let Some(Expr::Sig(sid)) = args.get(formal_idx) else {
            continue;
        };
        let width = cg.sig_total_width(*sid);
        let masked = if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({}) & {}", bindings[i], mask)
        } else {
            bindings[i].clone()
        };
        writeln!(cg.out, "{pad}self.sig[{sid}] = {masked};")
            .expect("write to String is infallible");
        if cg.aot_4state() {
            writeln!(cg.out, "{pad}self.sig_x[{sid}] = 0;").expect("write to String is infallible");
        }
    }

    // Write-uplevel write-back: write to the enclosing flat signal.
    for (j, &(_, enclosing)) in write_up.iter().enumerate() {
        let idx = copyback.len() + j;
        let width = cg.sig_total_width(enclosing);
        let masked = if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({}) & {}", bindings[idx], mask)
        } else {
            bindings[idx].clone()
        };
        writeln!(cg.out, "{pad}self.sig[{enclosing}] = {masked};")
            .expect("write to String is infallible");
        if cg.aot_4state() {
            writeln!(cg.out, "{pad}self.sig_x[{enclosing}] = 0;")
                .expect("write to String is infallible");
        }
    }
}
