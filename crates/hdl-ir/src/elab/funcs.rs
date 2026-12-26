//! Package function registration and same-signature dedup for the flat
//! function table. Split out of `elab.rs` to keep it at its standards
//! baseline.

use super::*;

/// The flat-image `FlatFunc` of a lowered `FuncIr`: the return value is
/// slot 0, then args, then locals (`slots`); the body is cloned as-is —
/// the lowerer already emitted slot ids, so it is NOT remapped through
/// the module map.
pub(super) fn flat_func_from(f: &FuncIr, slots: Vec<usize>, body: Arc<Stmt>) -> FlatFunc {
    FlatFunc {
        name: f.name.clone(),
        ret_width: f.ret_width,
        ret_ty: f.ret_ty.clone(),
        arity: f.args.len(),
        slots,
        formal_types: f.args.iter().map(|(_, _, t)| t.clone()).collect(),
        formal_enums: f.formal_enums.clone(),
        arg_real_ranges: f.arg_real_ranges.clone(),
        local_real_ranges: f.local_real_ranges.clone(),
        defaults: f.defaults.clone(),
        modes: f.modes.clone(),
        classes: f.classes.clone(),
        hidden: f.hidden.clone(),
        dyn_locals: f.dyn_locals.clone(),
        local_kinds: f.locals.iter().map(|l| l.kind).collect(),
        uplevel: f.uplevel.clone(),
        body,
    }
}

/// Package function bodies (visible via `use lib.pkg.all;`) are callable
/// at runtime too — register them like module functions. Bodies live in
/// slot space, so they are cloned without remapping. Unbound generic
/// packages (still carrying generics) are skipped: in VHDL they are only
/// usable through an instantiation, whose bound copy is registered under
/// its own name. Sorted order keeps the registration deterministic when
/// several packages export the same function name.
pub(super) fn register_pkg_func_bodies(design: &Design, f: &mut Flat) {
    let mut pkg_names: Vec<&String> = design.packages.keys().collect();
    pkg_names.sort();
    for pn in pkg_names {
        let p = &design.packages[pn];
        if !p.generics.is_empty() {
            continue;
        }
        for func in &p.functions {
            let mut slots: Vec<usize> = vec![func.ret_width.max(1)];
            slots.extend(func.args.iter().map(|(_, w, _)| *w));
            slots.extend(func.locals.iter().map(|l| l.width));
            f.functions
                .push(flat_func_from(func, slots, Arc::new(func.body.clone())));
        }
    }
}

/// Package-spec functions and their package-body definitions lower as
/// separate design units, so the interface-only stub and the real body both
/// reach this list. The body wins (matching the simulator's overload table,
/// where a later same-signature registration replaces the earlier one), and
/// the interface defaults recorded on the spec (`w : natural := 8`) carry
/// over when the body's interface omits them. A real body replaces an
/// interface-only stub; two real bodies with the same formal widths are
/// genuine overloads and coexist (dispatch separates them by actual width
/// where it can, and the recursion deviation covers the rest).
pub(super) fn dedup_functions(f: &mut Flat) {
    let same_sig = |a: &FlatFunc, b: &FlatFunc| {
        a.name.eq_ignore_ascii_case(&b.name)
            && a.arity == b.arity
            && a.slots[1..=a.arity] == b.slots[1..=b.arity]
    };
    let mut merged: Vec<FlatFunc> = Vec::with_capacity(f.functions.len());
    let has_defaults = |d: &[Option<Value>]| d.iter().any(|d| d.is_some());
    for func in std::mem::take(&mut f.functions) {
        match merged.iter().position(|m| same_sig(m, &func)) {
            Some(i) => {
                let mut func = func;
                // Defaults: whichever side recorded them wins.
                if !has_defaults(&func.defaults) {
                    func.defaults = merged[i].defaults.clone();
                }
                // A real body replaces an interface-only stub; a stub never
                // displaces a real body. Two REAL bodies with the same
                // formal widths are genuine overloads the width model
                // cannot separate (`conj(complex_t)` vs
                // `conj(complex_float_array)`, both w194) — they must
                // coexist, or element-wise recursion inside one of them
                // resolves back to itself and never terminates.
                if is_bodiless(&merged[i].body) {
                    merged[i] = func;
                } else if !is_bodiless(&func.body) {
                    merged.push(func);
                }
            }
            None => merged.push(func),
        }
    }
    f.functions = merged;
}
