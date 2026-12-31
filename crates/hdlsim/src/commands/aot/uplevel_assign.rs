//! Continuous-assign wake guards for calls with uplevel reads.

use super::codegen::Codegen;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

#[derive(Clone)]
pub(super) struct InputGuard {
    pub(super) ai: usize,
    pub(super) offset: usize,
    pub(super) inputs: Vec<SigId>,
}

pub(super) fn collect(flat: &Flat) -> Vec<InputGuard> {
    let mut guards = Vec::new();
    let mut offset = 0;
    for (ai, assign) in flat.assigns.iter().enumerate() {
        let mut inputs = Vec::new();
        if !walk_calls(flat, &assign.rhs, &mut inputs) {
            continue;
        }
        assign.rhs.collect_sigs(&mut inputs);
        assign.lhs.collect_lvalue_reads(&mut inputs);
        inputs.sort_unstable();
        inputs.dedup();
        let input_count = inputs.len();
        guards.push(InputGuard { ai, offset, inputs });
        offset += input_count;
    }
    guards
}

fn call_function<'a>(flat: &'a Flat, name: &str, args: &[Expr]) -> Option<&'a FlatFunc> {
    let arg_real = |arg: &Expr| super::real::expr_is_real(flat, arg);
    super::funcall::lookup::resolve_call(flat, name, args, &arg_real)
        .and_then(|idx| flat.functions.get(idx))
}

fn record_call_reads(f: &FlatFunc, out: &mut Vec<SigId>) {
    let mut reads = Vec::new();
    f.body.collect_sigs(&mut reads);
    for (_, width) in &f.dyn_locals {
        width.collect_sigs(&mut reads);
    }
    reads.retain(|sid| *sid as usize >= f.slots.len());
    out.extend(reads);
}

fn walk_calls(flat: &Flat, e: &Expr, reads: &mut Vec<SigId>) -> bool {
    match e {
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => false,
        Expr::Call { name, args, .. } => {
            let hidden = if let Some(f) = call_function(flat, name, args) {
                record_call_reads(f, reads);
                !f.uplevel.is_empty()
            } else {
                false
            };
            hidden || args.iter().any(|arg| walk_calls(flat, arg, reads))
        }
        Expr::Bin { l, r, .. } => walk_calls(flat, l, reads) || walk_calls(flat, r, reads),
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::ToInt(e)
        | Expr::Stream { e, .. }
        | Expr::Resize { e, .. }
        | Expr::ToString { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e) => walk_calls(flat, e, reads),
        Expr::Cond { c, t, e } => {
            walk_calls(flat, c, reads) || walk_calls(flat, t, reads) || walk_calls(flat, e, reads)
        }
        Expr::Concat(parts) => parts.iter().any(|part| walk_calls(flat, part, reads)),
        Expr::Replicate { count, e } => {
            walk_calls(flat, count, reads) || walk_calls(flat, e, reads)
        }
        Expr::Sel { e, msb, lsb } => {
            walk_calls(flat, e, reads)
                || walk_calls(flat, msb, reads)
                || walk_calls(flat, lsb, reads)
        }
        Expr::Idx { e, i } => walk_calls(flat, e, reads) || walk_calls(flat, i, reads),
    }
}

fn input_count(cg: &Codegen) -> usize {
    cg.uplevel_guards
        .iter()
        .map(|guard| guard.inputs.len())
        .sum()
}

pub(super) fn emit_fields(cg: &mut Codegen) {
    if cg.uplevel_guards.is_empty() {
        return;
    }
    let ty = cg.ty;
    let assigns = cg.flat.assigns.len();
    let inputs = input_count(cg);
    writeln!(cg.out, "    uplevel_prev: [{ty}; {inputs}],").expect("write to String is infallible");
    writeln!(cg.out, "    uplevel_prev_valid: [bool; {assigns}],")
        .expect("write to String is infallible");
    if cg.aot_4state() {
        writeln!(cg.out, "    uplevel_prev_x: [{ty}; {inputs}],")
            .expect("write to String is infallible");
    }
}

pub(super) fn emit_ctor(cg: &mut Codegen) {
    if cg.uplevel_guards.is_empty() {
        return;
    }
    let assigns = cg.flat.assigns.len();
    let inputs = input_count(cg);
    writeln!(cg.out, "            uplevel_prev: [0; {inputs}],")
        .expect("write to String is infallible");
    writeln!(
        cg.out,
        "            uplevel_prev_valid: [false; {assigns}],"
    )
    .expect("write to String is infallible");
    if cg.aot_4state() {
        writeln!(cg.out, "            uplevel_prev_x: [0; {inputs}],")
            .expect("write to String is infallible");
    }
}

pub(super) fn emit_guard_start(cg: &mut Codegen, guard: &InputGuard) {
    let mut condition = format!("!self.uplevel_prev_valid[{}]", guard.ai);
    for (index, sid) in guard.inputs.iter().enumerate() {
        let slot = guard.offset + index;
        condition.push_str(&format!(" || self.uplevel_prev[{slot}] != self.sig[{sid}]"));
        if cg.aot_4state() {
            condition.push_str(&format!(
                " || self.uplevel_prev_x[{slot}] != self.sig_x[{sid}]"
            ));
        }
    }
    writeln!(cg.out, "        if {condition} {{").expect("write to String is infallible");
    writeln!(
        cg.out,
        "            self.uplevel_prev_valid[{}] = true;",
        guard.ai
    )
    .expect("write to String is infallible");
    for (index, sid) in guard.inputs.iter().enumerate() {
        let slot = guard.offset + index;
        writeln!(
            cg.out,
            "            self.uplevel_prev[{slot}] = self.sig[{sid}];"
        )
        .expect("write to String is infallible");
        if cg.aot_4state() {
            writeln!(
                cg.out,
                "            self.uplevel_prev_x[{slot}] = self.sig_x[{sid}];"
            )
            .expect("write to String is infallible");
        }
    }
}

pub(super) fn emit_guard_end(cg: &mut Codegen) {
    writeln!(cg.out, "        }}").expect("write to String is infallible");
}
