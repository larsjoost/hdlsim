//! Static capability analysis for the AOT function subset.
//!
//! Everything here runs at check time, before any code is generated:
//! signature acceptance, the body walk that proves every slot read is
//! definitely written, table resolution (find_function/find_callee), and
//! the per-call-site checks. The codegen half of the module
//! (`super`) emits the accepted functions as Rust methods.

use super::super::codegen::Codegen;
use super::body::supported_body;
use super::lookup::{display_name, find_function};
use super::reject;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::ir::{ArgMode, FormalClass};
use hdl_ir::{Expr, SigId, Value};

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
    reject::memo(index, || {
        let Some(f) = flat.functions.get(index) else {
            return false;
        };
        reject::push_stack(index);
        let sig = supported_signature(flat, f);
        let body = sig && supported_body(Some((flat, index)), &f.body, f, false);
        reject::pop_stack();
        if !(sig && body) {
            // The deepest reject site notes first; this fallback names
            // the function only when nothing deeper did (e.g. a body
            // gate with no expr/stmt-level detail).
            reject::note_detail(
                display_name(&f.name),
                if sig {
                    "body rejected".to_string()
                } else {
                    "unsupported signature".to_string()
                },
            );
        }
        sig && body
    })
}

/// Whether a procedure (a FlatFunc called via Stmt::SysCall, not Expr::Call)
/// is supported for AOT codegen. Same signature and body checks as
/// functions, except the implicit-return-slot proof is skipped — procedures
/// have no return value. The minimal subset supported here uses &self
/// methods (all-In formals, read-only uplevel, no copy-back); out/inout
/// copy-back and write uplevel need &mut self and stay out of the subset.
pub(in super::super) fn supported_procedure(flat: &Flat, index: usize) -> bool {
    // No reject::memo here: the memo is shared with supported_function,
    // which has different logic (implicit-return check). Sharing the memo
    // would cache function results under procedure queries and vice versa.
    let Some(f) = flat.functions.get(index) else {
        return false;
    };
    reject::push_stack(index);
    let sig = supported_procedure_signature(flat, f);
    let body = sig && supported_body(Some((flat, index)), &f.body, f, true);
    reject::pop_stack();
    if !(sig && body) {
        reject::note_detail(
            display_name(&f.name),
            if sig {
                "body rejected".to_string()
            } else {
                "unsupported signature".to_string()
            },
        );
    }
    sig && body
}

/// Procedure signature check: same clauses as `supported_signature_clauses`
/// but allows `Out`/`Inout` formal modes (copy-back is emitted at the call
/// site via tuple return) and skips the return-slot checks (procedures have
/// no return value). Signal-class formals still stay out of the subset.
fn supported_procedure_signature(flat: &Flat, f: &FlatFunc) -> bool {
    let clauses = [
        ("slots.len > arity", f.slots.len() > f.arity),
        ("slots_typed_ok", slots_typed_ok(f)),
        (
            "arg_real_ranges",
            f.arg_real_ranges.iter().enumerate().all(|(i, rr)| {
                rr.is_empty() || real_ranges_ok(rr, f.slots.get(i + 1).copied().unwrap_or(0))
            }),
        ),
        ("local_ranges_covered", local_ranges_covered(f)),
        (
            "defaults",
            f.defaults.iter().enumerate().all(|(i, d)| match d {
                None => true,
                Some(v) => default_ok(v, f.slots.get(i + 1).copied().unwrap_or(0)),
            }),
        ),
        ("hidden_slots_ok", hidden_slots_ok(f)),
        ("dyn_locals_empty", f.dyn_locals.is_empty()),
        ("uplevel_not_real", {
            // Write uplevel is admitted for procedures via tuple return
            // (same mechanism as out/inout copy-back). Real-typed uplevel
            // stays out — the raw-bits pass would miscompile f64 slots.
            f.uplevel
                .iter()
                .all(|&(_, enclosing)| !super::super::real::sig_is_real(flat, enclosing))
        }),
        (
            "classes_not_signal",
            f.classes.iter().all(|class| *class != FormalClass::Signal),
        ),
        ("wide_slots_ok", super::wide::slots_ok(f)),
    ];
    clauses.iter().all(|(_, ok)| *ok)
}

/// An interface default the AOT can seed at call sites: a known
/// non-real value no wider than 64 bits whose value fits the formal's
/// slot. The interpreter resizes the stored default to the slot; the
/// AOT emits the bits masked, which matches only when the value fits.
fn default_ok(v: &Value, formal_width: usize) -> bool {
    !v.real
        && v.is_known()
        && v.width() <= 64
        && v.to_u64()
            .is_some_and(|val| formal_width >= 64 || val < (1u64 << formal_width))
}

fn supported_signature(flat: &Flat, f: &FlatFunc) -> bool {
    supported_signature_clauses(flat, f)
}

/// All SigIds a function's hidden shape slots occupy (lo/asc/per-dim
/// lo+size for each shape-bound formal).
pub(in super::super) fn hidden_slot_ids(f: &FlatFunc) -> Vec<SigId> {
    let mut ids = Vec::new();
    for h in &f.hidden {
        ids.push(h.lo);
        ids.push(h.asc);
        for &(lo, size) in &h.dims {
            ids.push(lo);
            ids.push(size);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Whether `formal` (0-based) is a shape-bound (unconstrained array)
/// formal of `f`.
pub(in super::super) fn is_shape_bound(f: &FlatFunc, formal: usize) -> bool {
    f.hidden.iter().any(|h| h.formal == formal)
}

/// The FormalShape record for a shape-bound formal, if any.
pub(in super::super) fn shape_of(f: &FlatFunc, formal: usize) -> Option<&hdl_ir::FormalShape> {
    f.hidden.iter().find(|h| h.formal == formal)
}

/// Hidden shape slots are admissible when every slot they name lies
/// inside the frame beyond the formals (slots 1..=arity are the formal
/// values; slot 0 is the return) and carries a sane width. The slots are
/// seeded at call time from the call's shape binds (or the recorded
/// fallback), so the body may read them like pre-written locals.
fn hidden_slots_ok(f: &FlatFunc) -> bool {
    hidden_slot_ids(f).iter().all(|&sid| {
        let idx = sid as usize;
        idx > f.arity && idx < f.slots.len() && f.slots[idx] > 0 && f.slots[idx] <= 128
    })
}

fn supported_signature_clauses(flat: &Flat, f: &FlatFunc) -> bool {
    f.ret_width > 0
        && f.slots.len() > f.arity
        && f.slots.first() == Some(&f.ret_width)
        && slots_typed_ok(f)
        && f.arg_real_ranges.iter().enumerate().all(|(i, rr)| {
            rr.is_empty() || real_ranges_ok(rr, f.slots.get(i + 1).copied().unwrap_or(0))
        })
        && local_ranges_covered(f)
        && f.defaults.iter().enumerate().all(|(i, d)| match d {
            None => true,
            Some(v) => default_ok(v, f.slots.get(i + 1).copied().unwrap_or(0)),
        })
        && hidden_slots_ok(f)
        && f.dyn_locals.is_empty()
        // Uplevel references are admitted only when every shadow slot is
        // read-only in the body (read_only_uplevel returns the full list).
        // Read-only uplevel is seeded as extra call arguments — no write-back
        // needed, so `&self` function methods can support it. Write uplevel
        // requires `&mut self` and stays out of the subset.
        && {
            let ro = super::uplevel::read_only_uplevel(flat, f);
            ro.len() == f.uplevel.len()
        }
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
/// flags frame slots unsigned too, so the two backends agree. Aggregate
/// type marks (records, arrays) ride their slot as plain bits: field
/// access lowers to literal selects the wide proof accepts, and a
/// recorded real field decodes through the slot's real ranges. A
/// mis-typed aggregate slot would still silently reinterpret bits, so
/// acceptance is bounded by the slot width (2..=128) and the recorded
/// ranges' well-formedness (`real_ranges_ok`).
fn slots_typed_ok(f: &FlatFunc) -> bool {
    let ret_real = f.ret_ty == "real";
    let ret_aggregate = !ret_real && is_aggregate_mark(&f.ret_ty);
    if !(f.ret_ty.is_empty()
        || (ret_real && f.ret_width == 64)
        || (!ret_real && SCALAR_TYPE_MARKS.contains(&f.ret_ty.as_str()))
        || ret_aggregate)
    {
        return false;
    }
    if ret_aggregate && !(f.ret_width >= 2 && f.ret_width <= 128) {
        return false;
    }
    f.formal_types.iter().enumerate().all(|(i, t)| {
        let width = f.slots.get(i + 1).copied().unwrap_or(0);
        if f.formal_enums.contains(&i) {
            // An enum formal rides its slot as plain literal-position
            // bits — the same storage as the integer-family scalars.
            return width > 0;
        }
        if is_aggregate_mark(t) {
            // A non-empty type mark that is neither `real` nor an
            // integer-family scalar: record/array field slots. Hidden
            // (unconstrained) formals never reach here — `hidden` must
            // already be empty, and they are rejected above.
            return (2..=128).contains(&width);
        }
        formal_type_ok(t, width)
    })
}

/// Whether a type mark is an aggregate (record/array) subtype mark: a
/// non-empty mark that is neither `real` nor an integer-family scalar.
/// Enum marks are dispatched earlier (`formal_enums`) and never reach
/// this.
fn is_aggregate_mark(mark: &str) -> bool {
    !mark.is_empty() && mark != "real" && !SCALAR_TYPE_MARKS.contains(&mark)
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
/// array-of-real return shape stays unsupported. A non-real slot entry
/// is an aggregate local's recorded real fields: accepted when the
/// ranges are well-formed for the f64 decode.
fn local_ranges_covered(f: &FlatFunc) -> bool {
    f.local_real_ranges.iter().all(|(id, ranges)| {
        let slot = *id as usize;
        slot == 0 && f.ret_ty == "real"
            || super::real::slot_is_real(f, slot)
            || real_ranges_ok(ranges, f.slots.get(slot).copied().unwrap_or(0))
    })
}

/// Well-formedness of recorded real-field ranges for the AOT f64 decode:
/// each range is exactly the 64-bit IEEE-754 pattern width and lies
/// inside the owning slot. Anything else leaves bits uninterpreted
/// between backends and stays rejected.
fn real_ranges_ok(ranges: &[(u32, u32)], slot_width: usize) -> bool {
    !ranges.is_empty()
        && ranges
            .iter()
            .all(|&(lo, hi)| hi >= lo && (hi - lo + 1) == 64 && (hi as usize) < slot_width)
}

const SCALAR_TYPE_MARKS: &[&str] = &[
    "integer",
    "natural",
    "positive",
    "boolean",
    "std_ulogic",
    "bit",
];

/// Check whether a call site is within the AOT runtime subset.
pub(super) fn check_call(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    let arg_real = |arg: &Expr| super::super::real::expr_is_real(flat, arg);
    let Some(idx) = find_function(flat, name, args, &arg_real) else {
        return Err(format!(
            "unsupported expr: function '{}'",
            display_name(name)
        ));
    };
    let f = &flat.functions[idx];
    for (i, arg) in args.iter().enumerate() {
        let formal_width = f.slots[i + 1];
        let arg_width = super::super::expr::expr_width(flat, arg);
        // A shape-bound formal's slot width is the element-width
        // placeholder; the interpreter keeps the actual at its full
        // width (the slot is a lower bound, never a truncation). Skip
        // the static width fit — the codegen passes the actual unmasked.
        if is_shape_bound(f, i) {
            if arg_width == 0 || arg_width > 128 {
                return Err(format!(
                    "unsupported expr: function '{}' arg {i} width",
                    display_name(name)
                ));
            }
            super::super::check::check_expr(flat, arg)?;
            continue;
        }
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
    let arg_real = |arg: &Expr| super::super::real::expr_is_real(flat, arg);
    find_function(flat, name, args, &arg_real).map(|idx| flat.functions[idx].ret_width.max(1))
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
