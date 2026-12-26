//! Call-name resolution over the flat function table.
//!
//! The lowerer emits call names in the same unit-scoped form as the
//! table entries (`aot_real_func/tb\u{1f}scale#real`); a call may drop the
//! `#<retty>` return-type specialization suffix, and the table carries
//! both spec-stub and body views of the same function. Resolution is
//! two-tier (exact arity, then defaulted formals) and requires a
//! unique candidate per pass — genuine same-arity overloads stay
//! ambiguous and fall back to the interpreter.

use hdl_ir::elab::{Flat, FlatFunc};

use super::check::{supported_function, supported_leaf_function};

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

/// Whether the omitted trailing formals of a `nargs`-actual call all
/// carry interface defaults (the interpreter binds those from
/// `FuncIr::defaults`, tiered after exact-arity matches — see the sim's
/// `func_fits`).
fn defaults_fit(f: &FlatFunc, nargs: usize) -> bool {
    f.arity > nargs
        && f.defaults
            .get(nargs..f.arity)
            .is_some_and(|tail| tail.iter().all(|d| d.is_some()))
}

/// Two-tier name lookup mirroring the interpreter's resolution order:
/// exact-arity matches first, then calls whose omitted trailing formals
/// all carry interface defaults. Each name pass (full designator, then
/// the `#`-stripped base) applies `eligible` — the caller's support gate
/// (full support for process-level lookups, callee support in bodies).
fn tiered_find(
    flat: &Flat,
    name: &str,
    nargs: usize,
    eligible: impl Fn(&Flat, usize, &FlatFunc) -> bool,
) -> Option<usize> {
    let full = name.to_ascii_lowercase();
    let base = full.split('#').next().unwrap_or(&full).to_string();
    let names: [String; 2] = [full.clone(), base];
    for lower in names {
        let is_full = lower == full;
        let matches: Vec<usize> = flat
            .functions
            .iter()
            .enumerate()
            .filter(|(idx, f)| {
                let fname = if is_full {
                    f.name.as_str()
                } else {
                    f.name.split('#').next().unwrap_or(&f.name)
                };
                fname.to_ascii_lowercase() == lower && eligible(flat, *idx, f)
            })
            .map(|(idx, _)| idx)
            .collect();
        let exact: Vec<usize> = matches
            .iter()
            .copied()
            .filter(|&idx| flat.functions[idx].arity == nargs)
            .collect();
        if !exact.is_empty() {
            return unique_function(exact, flat);
        }
        let defaulted: Vec<usize> = matches
            .into_iter()
            .filter(|&idx| defaults_fit(&flat.functions[idx], nargs))
            .collect();
        if !defaulted.is_empty() {
            return unique_function(defaulted, flat);
        }
    }
    None
}

pub(in super::super) fn find_function(flat: &Flat, name: &str, arity: usize) -> Option<usize> {
    tiered_find(flat, name, arity, |flat, idx, _| {
        supported_function(flat, idx)
    })
}

pub(super) fn find_callee(flat: &Flat, name: &str, arity: usize, caller: usize) -> Option<usize> {
    tiered_find(flat, name, arity, |flat, idx, f| {
        callee_supported(flat, idx, f, caller)
    })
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
