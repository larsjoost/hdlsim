//! The function-body written proof.
//!
//! Walks a lowered function body tracking, at bit granularity, which
//! frame-slot bits have been definitely written (one `u128` mask per
//! slot — slots are ≤128 bits, `slots_ok`). Reads require the bits they
//! touch: the interpreter produces X for never-written bits while the
//! AOT is 2-state, so an unproven read must fall back to the
//! interpreter. Statement forms merge branch masks; call sites resolve
//! through the frame-aware callee lookup (`call_ok`).

mod stmt;

use super::super::expr::{
    is_clog2_call, is_current_time_call, is_random_call, is_urandom_range_call,
};
use super::lookup::{display_name, find_callee};
use super::reject;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{Expr, ShapeBind, SigId, Stmt};

pub(super) fn supported_body(
    flat: Option<(&Flat, usize)>,
    stmt: &Stmt,
    f: &FlatFunc,
    is_procedure: bool,
) -> bool {
    // Definitely-written tracking at bit granularity: one mask per slot
    // (slots are ≤128 bits — `slots_ok`). A whole-slot write sets every
    // bit, a field write sets its range; reads require the bits they
    // touch. Reads of never-written bits diverge (interpreter X, AOT 0).
    let mut written = vec![0u128; f.slots.len()];
    written[1..=f.arity].fill(u128::MAX);
    // Hidden shape slots (unconstrained array formals' lo/asc/dims) are
    // seeded at call time from the call's shape binds — treat them as
    // pre-written like the formal parameters themselves.
    for &sid in &super::check::hidden_slot_ids(f) {
        let idx = sid as usize;
        if idx < written.len() {
            written[idx] = u128::MAX;
        }
    }
    super::uplevel::mark_uplevel_prewritten(flat, f, &mut written);
    if !stmt::body_ok(flat, stmt, f, is_procedure, &mut written) {
        return false;
    }
    // The generated method ends by returning the return slot (`names[0]`,
    // emit_function). A Verilog function body has no explicit `Return` —
    // the function-name variable is returned by falling through — so that
    // implicit whole-slot read must be proven too, or partially-assigned
    // return values diverge (interpreter X, AOT 0). VHDL bodies always
    // carry an explicit Return (LRM-mandated), which body_ok already
    // proves through its own read check.
    if !is_procedure && !has_explicit_return(stmt) && !super::write::slot_full(&written, 0, f) {
        reject::note_detail(
            display_name(&f.name),
            "implicit return of a partially-written return slot (Verilog function-name variable; unassigned bits read X in the interpreter)".to_string(),
        );
        return false;
    }
    true
}

/// Whether the body carries an explicit `Return` statement anywhere.
fn has_explicit_return(stmt: &Stmt) -> bool {
    let mut found = false;
    walk_stmts(stmt, &mut |s| {
        if matches!(s, Stmt::Return(_)) {
            found = true;
        }
    });
    found
}

pub(super) fn walk_stmts<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Stmt)) {
    f(stmt);
    match stmt {
        Stmt::Spanned { inner, .. } => walk_stmts(inner, f),
        Stmt::Block(ss) => {
            for s in ss {
                walk_stmts(s, f);
            }
        }
        Stmt::If { then, els, .. } => {
            walk_stmts(then, f);
            if let Some(e) = els {
                walk_stmts(e, f);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                walk_stmts(body, f);
            }
            if let Some(d) = default {
                walk_stmts(d, f);
            }
        }
        Stmt::Delay { stmt, .. } => walk_stmts(stmt, f),
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => walk_stmts(body, f),
        Stmt::For {
            init, step, body, ..
        } => {
            walk_stmts(init, f);
            walk_stmts(step, f);
            walk_stmts(body, f);
        }
        _ => {}
    }
}

/// The bounded-read arms of `expr_ok` (`Sig`/`Sel`/`Idx`): reads whose
/// touched bit range can be pinned exactly. A whole-slot read needs the
/// slot fully written; a field slice or single bit only its range.
/// Unbounded shapes (nested bases, runtime indexes) fall back to the
/// base's own whole-read proof.
fn bounded_read_ok(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    f: &FlatFunc,
    written: &[u128],
) -> bool {
    match expr {
        Expr::Sig(slot) => {
            let idx = *slot as usize;
            if idx >= f.slots.len() {
                // A slot outside the function frame is a package or
                // enclosing-object read (constants, globals): the AOT
                // function frame has no seeding path for it (#1044).
                reject::note_detail(
                    display_name(&f.name),
                    format!(
                        "read of out-of-frame slot {idx} (package/enclosing-object read — outside the AOT function frame)"
                    ),
                );
                return false;
            }
            if !super::write::slot_full(written, idx, f) {
                // Reads of never-written bits diverge (interpreter X,
                // AOT 0) — the reason belongs in the fallback WARN.
                reject::note_detail(
                    display_name(&f.name),
                    format!("read of never-written slot {idx}"),
                );
                return false;
            }
            true
        }
        Expr::Sel { e, msb, lsb } => {
            // A field read on a frame slot touches only its range: check
            // those bits, not the whole slot (record fields are written
            // field-by-field). A runtime-indexed or nested read can't be
            // bounded this way, so its base must be fully written.
            if let Expr::Sig(base) = e.as_ref() {
                let base = *base as usize;
                if let Some((offset, width)) = super::write::sel_read_range(msb, lsb, f, base) {
                    return super::write::range_written(written, base, offset, width)
                        && expr_ok(flat, msb, f, written)
                        && expr_ok(flat, lsb, f, written);
                }
            }
            expr_ok(flat, e, f, written)
                && expr_ok(flat, msb, f, written)
                && expr_ok(flat, lsb, f, written)
        }
        Expr::Idx { e, i } => {
            // A single-bit read on a frame slot touches one bit — the
            // mirror of the Sel field read. A non-literal index or a
            // nested/out-of-frame base can't be bounded this way; it
            // falls through to the base's own check.
            if let (Expr::Sig(base), Some(bit)) = (e.as_ref(), super::write::literal_bound(i)) {
                let base = *base as usize;
                if f.slots.get(base).is_some_and(|&w| (bit as usize) < w) {
                    return super::write::range_written(written, base, bit, 1)
                        && expr_ok(flat, i, f, written);
                }
            }
            expr_ok(flat, e, f, written) && expr_ok(flat, i, f, written)
        }
        _ => true,
    }
}

/// A slot attribute ('length/'low/'high) on a frame slot resolves
/// statically from the slot table: flat frame slots are 0-based, so 'low
/// is 0, 'length is the slot width, 'high is width-1. These are
/// compile-time constants that read no slot bits. A slot outside the
/// frame is a package/enclosing-object read — rejected like any other
/// out-of-frame read.
fn sig_attr_ok(sig: SigId, attr: &str, f: &FlatFunc) -> bool {
    let idx = sig as usize;
    if idx >= f.slots.len() {
        reject::note_detail(
            display_name(&f.name),
            format!(
                "read of out-of-frame slot {idx} attribute '{attr} (package/enclosing-object read — outside the AOT function frame)"
            ),
        );
        return false;
    }
    matches!(attr, "length" | "low" | "high")
}

/// Check that an expression only reads written slots and proven leaf calls.
pub(super) fn expr_ok(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    f: &FlatFunc,
    written: &[u128],
) -> bool {
    if !super::wide::expr_ok(flat, expr, f) {
        return false;
    }
    match expr {
        // Literals: real values (folded real constants) ride the same
        // path — `gen_operand_f64` decodes them, `try_gen_expr_real`
        // encodes them at the assignment.
        Expr::Lit(_) | Expr::Real(_) => true,
        Expr::SigAttr { sig, attr } => sig_attr_ok(*sig, attr, f),
        Expr::Sig(_) | Expr::Sel { .. } | Expr::Idx { .. } => {
            bounded_read_ok(flat, expr, f, written)
        }
        Expr::Un { e, .. } => expr_ok(flat, e, f, written),
        Expr::Bin { l, r, .. } => expr_ok(flat, l, f, written) && expr_ok(flat, r, f, written),
        Expr::Cond { c, t, e } => {
            expr_ok(flat, c, f, written)
                && expr_ok(flat, t, f, written)
                && expr_ok(flat, e, f, written)
        }
        Expr::Signed(e) | Expr::Resize { e, .. } => expr_ok(flat, e, f, written),
        // `conv_integer` lowers to `ToInt` — the 32-bit unsigned resize
        // the codegen emits via `gen_resize`.
        Expr::ToInt(e) => expr_ok(flat, e, f, written),
        Expr::Replicate { count, e } => {
            expr_ok(flat, count, f, written) && expr_ok(flat, e, f, written)
        }
        Expr::Concat(parts) => parts.iter().all(|p| expr_ok(flat, p, f, written)),
        Expr::Stream { e, slice } => stream_ok(flat, e, *slice, f, written),
        Expr::Call { name, args, shapes } => {
            // The builtin `ieee.math_real` transcendentals (`$mathreal::`
            // rewrite — a bodied user overload shadows the rewrite, so the
            // node is always the builtin): no shapes, no frame writes,
            // operands decode at codegen like the interpreter's
            // `operand_f64_flagged`.
            if super::super::real::mathreal_op(name, args.len()).is_some() {
                return shapes.is_empty() && args.iter().all(|a| expr_ok(flat, a, f, written));
            }
            // The lowerer-internal `$const_idx` (constant-array row
            // reads): an internal shape, not a table function — resolve
            // nothing, just prove the operands. The base read (`Expr::Sig`
            // over the package constant's slot) is rejected by expr_ok's
            // frame check when it lies outside the function frame.
            if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 {
                return shapes.is_empty() && args.iter().all(|a| expr_ok(flat, a, f, written));
            }
            if is_current_time_call(name, args) || is_random_call(name, args) {
                return shapes.is_empty();
            }
            if is_clog2_call(name, args) || is_urandom_range_call(name, args) {
                return shapes.is_empty() && args.iter().all(|a| expr_ok(flat, a, f, written));
            }
            call_ok(flat, f, name, args, shapes, written)
        }
        other => {
            reject::note_detail(
                display_name(&f.name),
                format!("unsupported expression ({})", reject::expr_kind(other)),
            );
            false
        }
    }
}

/// Check a streaming-operator expression in a function body. Same exactness
/// rule as the process-level `stream::check_exact`: a short top chunk would
/// introduce X bits the 2-state AOT cannot represent. Width is computed
/// against the function's slot widths (`func_expr_width`), not the flat
/// signal widths. Extracted from `expr_ok` to keep it under the 50-line
/// split standard.
fn stream_ok(
    flat: Option<(&Flat, usize)>,
    e: &Expr,
    slice: u32,
    f: &FlatFunc,
    written: &[u128],
) -> bool {
    if !expr_ok(flat, e, f, written) {
        return false;
    }
    let width = super::func_expr_width(e, &f.slots, flat);
    let slice = slice.max(1) as usize;
    if width == 0 || width > 128 || width % slice != 0 {
        reject::note_detail(
            display_name(&f.name),
            "unsupported expression (stream with short top chunk)".to_string(),
        );
        return false;
    }
    true
}

fn call_ok(
    flat: Option<(&Flat, usize)>,
    caller: &FlatFunc,
    name: &str,
    args: &[Expr],
    shapes: &[ShapeBind],
    written: &[u128],
) -> bool {
    let Some((flat, caller_index)) = flat else {
        return false;
    };
    let caller_f = &flat.functions[caller_index];
    let arg_real =
        |arg: &Expr| super::real::expr_is_real(Some((flat, caller_index)), caller_f, arg);
    let Some(callee) = find_callee(flat, name, args, &arg_real, caller_index) else {
        reject::note_detail(
            display_name(&caller.name),
            format!(
                "no resolvable callee '{}' (ambiguous or missing)",
                display_name(name)
            ),
        );
        return false;
    };
    let f = &flat.functions[callee];
    let context = Some((flat, caller_index));
    // Shape binds on shape-bound formals are now supported: the bind
    // expressions evaluate in the caller's context and seed the callee's
    // hidden slots at codegen (gen_call passes them as extra arguments).
    // A bind on a formal with no hidden slots is inert IR the AOT never
    // emits — accepted without inspecting the bound expressions.
    for (index, arg) in args.iter().enumerate() {
        let Some(formal_width) = f.slots.get(index + 1).copied() else {
            return false;
        };
        let arg_width = super::func_expr_width(arg, &caller.slots, context);
        // A shape-bound formal's slot width is the element-width
        // placeholder, not the actual's width — the interpreter keeps the
        // actual at its full width (the slot is a lower bound, never a
        // truncation). Skip the static width fit for those formals; the
        // codegen passes the actual unmasked.
        let width_ok = if super::check::is_shape_bound(f, index) {
            arg_width > 0 && arg_width <= 128
        } else {
            arg_width > 0
                && formal_width <= 128
                && (arg_width <= formal_width || crate::commands::run_options().aot_4state)
        };
        if !(width_ok
            && (formal_width <= 64 || super::wide::func_call_arg_ok(context, arg, caller))
            && expr_ok(context, arg, caller, written))
        {
            return false;
        }
    }
    // Shape-bind bound expressions must themselves be supported in the
    // caller's context — they are emitted as call arguments.
    for b in shapes {
        if !expr_ok(context, &b.lo, caller, written)
            || !expr_ok(context, &b.asc, caller, written)
            || b.dims.iter().any(|(lo, n)| {
                !expr_ok(context, lo, caller, written) || !expr_ok(context, n, caller, written)
            })
        {
            return false;
        }
    }
    true
}
