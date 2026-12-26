//! Static capability analysis for the AOT function subset.
//!
//! Everything here runs at check time, before any code is generated:
//! signature acceptance, the body walk that proves every slot read is
//! definitely written, table resolution (find_function/find_callee), and
//! the per-call-site checks. The codegen half of the module
//! (`super`) emits the accepted functions as Rust methods.

use super::super::codegen::Codegen;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::ir::{ArgMode, FormalClass};
use hdl_ir::{Expr, ShapeBind, Stmt};

/// Whether `e` is real-typed in the current codegen context. Function
/// bodies classify over the function's own slot typing (return type mark,
/// formal type marks, local kinds) since their `Expr::Sig` nodes are frame
/// slots, not signals; everything else over `flat.signals` metadata.
pub(in super::super) fn expr_is_real(cg: &Codegen, e: &Expr) -> bool {
    let Some(idx) = cg.func_call_index else {
        return super::super::real::expr_is_real(cg.flat, e);
    };
    let Some(f) = cg.flat.functions.get(idx) else {
        return false;
    };
    super::real::expr_is_real(Some((cg.flat, idx)), f, e)
}

/// A function is AOT-runtime-compatible when its signature needs no
/// runtime dispatch and its body uses only supported statements, expressions,
/// and calls to earlier functions or later leaf functions.
pub(in super::super) fn supported_function(flat: &Flat, index: usize) -> bool {
    let Some(f) = flat.functions.get(index) else {
        return false;
    };
    let sig = supported_signature(f);
    let body = supported_body(Some((flat, index)), &f.body, f);
    sig && body
}

fn supported_leaf_function(f: &FlatFunc) -> bool {
    supported_signature(f) && supported_body(None, &f.body, f)
}

fn supported_signature(f: &FlatFunc) -> bool {
    f.ret_width > 0
        && f.slots.len() > f.arity
        && f.slots.first() == Some(&f.ret_width)
        && slots_typed_ok(f)
        && f.arg_real_ranges.iter().all(|rr| rr.is_empty())
        && local_ranges_covered(f)
        && f.defaults.iter().all(|d| d.is_none())
        && f.hidden.is_empty()
        && f.dyn_locals.is_empty()
        && f.uplevel.is_empty()
        && f.modes.iter().all(|mode| *mode == ArgMode::In)
        && f.classes
            .iter()
            .all(|class| *class == FormalClass::Constant)
        && super::wide::slots_ok(f)
}

/// Return and formal type-mark acceptance: plain bit-width slots carry no
/// type mark; `real` requires the 64-bit IEEE-754 slot (the model real
/// signals use); the integer-family scalars are plain two's-complement
/// slots the codegen already treats as unsigned bits — the interpreter
/// flags frame slots unsigned too, so the two backends agree. Every other
/// named type mark (arrays, records, enums) stays unsupported — the frame
/// slots carry no type registry beyond this, and a mis-typed slot
/// silently reinterprets bits.
fn slots_typed_ok(f: &FlatFunc) -> bool {
    let ret_real = f.ret_ty == "real";
    if !(f.ret_ty.is_empty()
        || (ret_real && f.ret_width == 64)
        || (!ret_real && SCALAR_TYPE_MARKS.contains(&f.ret_ty.as_str())))
    {
        return false;
    }
    f.formal_types.iter().enumerate().all(|(i, t)| {
        let width = f.slots.get(i + 1).copied().unwrap_or(0);
        if f.formal_enums.contains(&i) {
            // An enum formal rides its slot as plain literal-position
            // bits — the same storage as the integer-family scalars.
            return width > 0;
        }
        formal_type_ok(t, width)
    })
}

/// Integer-family scalar type marks: width comes from the slot, storage
/// is plain bits in both backends.
fn formal_type_ok(mark: &str, width: usize) -> bool {
    mark.is_empty() || (mark == "real" && width == 64) || SCALAR_TYPE_MARKS.contains(&mark)
}

/// Local real-range entries must be covered by the compile-time
/// `local_kinds` table — the AOT's replacement for the interpreter's
/// runtime ranges (`slot_sel_real` reads `local_real_ranges` by absolute
/// slot; the kind table is parallel to the locals riding the frame from
/// slot `arity + 1`). Slot 0 (the return value) rides `ret_ty` and the
/// array-of-real return shape stays unsupported.
fn local_ranges_covered(f: &FlatFunc) -> bool {
    f.local_real_ranges.iter().all(|(id, _)| {
        let slot = *id as usize;
        slot == 0 && f.ret_ty == "real" || super::real::slot_is_real(f, slot)
    })
}

const SCALAR_TYPE_MARKS: &[&str] = &[
    "integer",
    "natural",
    "positive",
    "boolean",
    "std_ulogic",
    "bit",
];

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
        // A bounded for-loop: the init and step statements re-enter the
        // same tracking (the loop variable is a plain local slot), the
        // condition reads only written slots. Break/next stay outside the
        // subset (the `_` arm rejects them).
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            body_ok(flat, init, f, written)
                && expr_ok(flat, cond, f, written)
                && body_ok(flat, step, f, written)
                && body_ok(flat, body, f, written)
        }
        Stmt::Return(e) => expr_ok(flat, e, f, written),
        // A function-body `assert` (lowered to SysCall("assert")):
        // [cond, message?, severity?], mirroring the interpreter's
        // `latch_fn_report` and `emit_assert`. Severity failure aborts
        // with a bare `return;` in the generated code — that form cannot
        // exist inside a `-> ty` function method, so failure-severity
        // (and non-constant severity) asserts stay out of the subset.
        Stmt::SysCall { name, args, .. } if name == "assert" => assert_ok(flat, args, f, written),
        _ => false,
    }
}

/// Check a function-body assert: condition and optional message
/// generable, optional severity a constant other than `failure` (the
/// default severity is `error`, which prints and continues in both
/// backends).
fn assert_ok(flat: Option<(&Flat, usize)>, args: &[Expr], f: &FlatFunc, written: &[bool]) -> bool {
    let Some(cond) = args.first() else {
        return false;
    };
    expr_ok(flat, cond, f, written)
        && args
            .get(1)
            .map(|msg| expr_ok(flat, msg, f, written))
            .unwrap_or(true)
        && match args.get(2) {
            None => true,
            Some(sev) => super::super::expr::lit_string(sev)
                .map(|s| !s.eq_ignore_ascii_case("failure"))
                .unwrap_or(false),
        }
}

fn assign_ok(
    flat: Option<(&Flat, usize)>,
    lhs: &Expr,
    rhs: &Expr,
    f: &FlatFunc,
    written: &mut [bool],
) -> bool {
    if super::wide::has_wide_slots(f) && matches!(lhs, Expr::Sel { .. } | Expr::Idx { .. }) {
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
        Expr::Sel { e, msb, lsb } => super::write::partial_sel_ok(e, msb, lsb, f, written),
        Expr::Idx { e, i } => super::write::partial_idx_ok(e, i, f, written),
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
    let width = super::func_expr_width(expr, &f.slots, flat);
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
                value.is_known()
                    && !value.real
                    && value.width() <= 64
                    // The interpreter's case match resizes both sides to
                    // the max width and compares, so a choice matches iff
                    // its value equals the selector's — width equality is
                    // not required. Enum choices lower as 32-bit position
                    // literals against narrower slots.
                    && value
                        .to_u64()
                        .is_some_and(|val| width >= 64 || val < (1u64 << width))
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
    if !super::wide::expr_ok(flat, expr, f) {
        return false;
    }
    match expr {
        // Literals: real values (folded real constants) ride the same
        // path — `gen_operand_f64` decodes them, `try_gen_expr_real`
        // encodes them at the assignment.
        Expr::Lit(_) | Expr::Real(_) => true,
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
        Expr::Call { name, args, shapes } => {
            // The builtin `ieee.math_real` transcendentals (`$mathreal::`
            // rewrite — a bodied user overload shadows the rewrite, so the
            // node is always the builtin): no shapes, no frame writes,
            // operands decode at codegen like the interpreter's
            // `operand_f64_flagged`.
            if super::super::real::mathreal_op(name, args.len()).is_some() {
                return shapes.is_empty() && args.iter().all(|a| expr_ok(flat, a, f, written));
            }
            call_ok(flat, f, name, args, shapes, written)
        }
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
    let Some(callee) = find_callee(flat, name, args.len(), caller_index) else {
        return false;
    };
    let f = &flat.functions[callee];
    // A shape bind is observable only through the callee's hidden dim
    // slots (`'length`/`'range` reads through the formal, seeded from the
    // bind at call time) — a scalar formal has none, so its bind is inert
    // IR the AOT never emits. A bind on a shape-observing formal stays
    // unsupported: the dim slots are outside the AOT slot model.
    if shapes
        .iter()
        .any(|b| f.hidden.iter().any(|h| h.formal == b.formal))
    {
        return false;
    }
    args.iter().enumerate().all(|(index, arg)| {
        let Some(formal_width) = f.slots.get(index + 1).copied() else {
            return false;
        };
        let context = Some((flat, caller_index));
        let arg_width = super::func_expr_width(arg, &caller.slots, context);
        arg_width > 0
            && arg_width <= formal_width
            && (formal_width <= 64 || super::wide::func_call_arg_ok(context, arg, caller))
            && expr_ok(context, arg, caller, written)
    })
}

/// The function-table match for a call name. The lowerer emits call names
/// in the same unit-scoped form as the table entry they resolve to
/// (`aot_real_func/tb\u{1f}scale#real`); a call may drop the `#<retty>`
/// return-type specialization suffix (and the table carries both forms —
/// spec stub and body — for the same function). Exact match first, then
/// the `#`-stripped base; both must be unique, which preserves genuine
/// same-arity overloads as fallbacks (ambiguity → interpreter).
///
/// Duplicate table entries carry the same function lowered per design-unit
/// view; the interpreter's width dispatch picks the first fitting
/// candidate (`func_pick_width`). The AOT matches that when the entries
/// agree on their full type profile — VHDL forbids two subprograms with
/// the same designator and parameter/return profile (LRM 1076 §4.3), so
/// an equal profile is the same subprogram. Distinct profiles stay
/// ambiguous → interpreter.
fn same_function(a: &FlatFunc, b: &FlatFunc) -> bool {
    a.name == b.name
        && a.arity == b.arity
        && a.ret_width == b.ret_width
        && a.ret_ty == b.ret_ty
        && a.formal_types == b.formal_types
        && a.formal_enums == b.formal_enums
        && a.slots == b.slots
        && a.defaults == b.defaults
        && a.modes == b.modes
        && a.classes == b.classes
        && a.local_kinds == b.local_kinds
}

/// Reduce same-name same-arity matches to one function: identical
/// duplicates collapse to the first, distinct signatures are ambiguous.
fn unique_function(idxs: Vec<usize>, flat: &Flat) -> Option<usize> {
    let first = idxs.first().copied()?;
    idxs.iter()
        .all(|&i| same_function(&flat.functions[first], &flat.functions[i]))
        .then_some(first)
}

pub(in super::super) fn find_function(flat: &Flat, name: &str, arity: usize) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    let exact: Vec<usize> = flat
        .functions
        .iter()
        .enumerate()
        .filter(|(idx, f)| {
            f.name.to_ascii_lowercase() == lower
                && f.arity == arity
                && supported_function(flat, *idx)
        })
        .map(|(idx, _)| idx)
        .collect();
    if !exact.is_empty() {
        return unique_function(exact, flat);
    }
    let base = name.split('#').next().unwrap_or(name).to_ascii_lowercase();
    let matches: Vec<usize> = flat
        .functions
        .iter()
        .enumerate()
        .filter(|(idx, f)| {
            f.name
                .split('#')
                .next()
                .unwrap_or(&f.name)
                .to_ascii_lowercase()
                == base
                && f.arity == arity
                && supported_function(flat, *idx)
        })
        .map(|(idx, _)| idx)
        .collect();
    unique_function(matches, flat)
}

pub(super) fn find_callee(flat: &Flat, name: &str, arity: usize, caller: usize) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    let exact: Vec<usize> = flat
        .functions
        .iter()
        .enumerate()
        .filter(|(idx, f)| {
            f.name.to_ascii_lowercase() == lower
                && f.arity == arity
                && callee_supported(flat, *idx, f, caller)
        })
        .map(|(idx, _)| idx)
        .collect();
    if !exact.is_empty() {
        return unique_function(exact, flat);
    }
    let base = name.split('#').next().unwrap_or(name).to_ascii_lowercase();
    let matches: Vec<usize> = flat
        .functions
        .iter()
        .enumerate()
        .filter(|(idx, f)| {
            f.name
                .split('#')
                .next()
                .unwrap_or(&f.name)
                .to_ascii_lowercase()
                == base
                && f.arity == arity
                && callee_supported(flat, *idx, f, caller)
        })
        .map(|(idx, _)| idx)
        .collect();
    unique_function(matches, flat)
}

fn callee_supported(flat: &Flat, index: usize, f: &FlatFunc, caller: usize) -> bool {
    if index < caller {
        supported_function(flat, index)
    } else {
        supported_leaf_function(f)
    }
}

/// The designator as the source wrote it, for diagnostics: call names carry
/// the lowerer's scope + `#<retty>` suffix (`pkg/tb\u{1f}looped#real`), and a
/// fallback message should say `looped`, not the mangled form.
pub(super) fn display_name(name: &str) -> &str {
    let base = name.rsplit('\u{1f}').next().unwrap_or(name);
    base.split('#').next().unwrap_or(base)
}

/// Check whether a call site is within the AOT runtime subset.
pub(super) fn check_call(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    let Some(idx) = find_function(flat, name, args.len()) else {
        return Err(format!(
            "unsupported expr: function '{}'",
            display_name(name)
        ));
    };
    let f = &flat.functions[idx];
    for (i, arg) in args.iter().enumerate() {
        let formal_width = f.slots[i + 1];
        let arg_width = super::super::expr::expr_width(flat, arg);
        // A known literal whose value fits the formal's mask needs no
        // width fit: masking is then a no-op, matching the interpreter's
        // value-based binding (enum literals lower as 32-bit position
        // constants against narrower enum formals).
        let value_fits = matches!(arg, Expr::Lit(v) if v.is_known() && v.width() <= 64
            && v.to_u64().is_some_and(|val| formal_width >= 64 || val < (1u64 << formal_width)));
        if arg_width == 0 || (arg_width > formal_width && !value_fits) || formal_width > 128 {
            return Err(format!(
                "unsupported expr: function '{}' arg {i} width",
                display_name(name)
            ));
        }
        // A real formal takes a real actual and vice versa: widths alone
        // cannot tell an f64 bit pattern from a 64-bit integer, and a
        // silent reinterpretation would miscompile both directions.
        let formal_real = f.formal_types.get(i).map(|t| t == "real").unwrap_or(false);
        let actual_real = super::super::real::expr_is_real(flat, arg);
        if formal_real != actual_real {
            return Err(format!(
                "unsupported expr: function '{}' arg {i} type",
                display_name(name)
            ));
        }
        if formal_width > 64 && !super::wide::call_arg_ok(flat, arg) {
            return Err(format!(
                "unsupported expr: function '{}' arg {i} expression",
                display_name(name)
            ));
        }
        super::super::check::check_expr(flat, arg)?;
    }
    Ok(())
}

/// Width of a supported function call result, for `expr_width`.
pub(in super::super) fn call_width(flat: &Flat, name: &str, args: &[Expr]) -> Option<usize> {
    find_function(flat, name, args.len()).map(|idx| flat.functions[idx].ret_width.max(1))
}

/// Fallback check for expressions not matching any explicit `check_expr`
/// arm: user function calls go through `check_call`, everything else
/// through the `ToString` check.
pub(in super::super) fn check_fallback(flat: &Flat, e: &Expr) -> Result<(), String> {
    if let Expr::Call { name, args, .. } = e {
        return check_call(flat, name, args);
    }
    super::super::tostring::check(flat, e)
}
