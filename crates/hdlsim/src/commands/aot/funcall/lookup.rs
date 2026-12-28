//! Call-name resolution over the flat function table.
//!
//! The lowerer emits call names in the same unit-scoped form as the
//! table entries (`aot_real_func/tb\u{1f}scale#real`); a call may drop the
//! `#<retty>` return-type specialization suffix, and the table carries
//! both spec-stub and body views of the same function. Resolution is
//! two-tier (exact arity, then defaulted formals), filtered by the
//! actuals' type profile — the interpreter's overload dispatch picks the
//! candidate whose formal types match the actual types, so a real actual
//! must not select the integer-formal same-arity overload — and requires
//! a unique candidate per pass. Genuine same-profile overloads stay
//! ambiguous and fall back to the interpreter.

use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::Expr;
use std::cell::RefCell;
use std::collections::HashMap;

use super::check::supported_function;
use super::reject::{self, Captured};

/// Which support gate a lookup runs — part of the memo key, since the
/// same call shape resolves differently under a pass-through gate than
/// under the full support walk.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Gate {
    /// Full capability walk (`find_function`).
    Support,
    /// Resolution only (`resolve_call`/`resolve_callee`).
    Pass,
    /// Body-frame resolution with callee support (`find_callee`).
    Frame,
}

/// Memo value: the resolution outcome and, for a failed lookup, the
/// reject note replayed on cache hits so the WARN cause survives
/// memoization.
type ResolveMemo =
    HashMap<(Gate, Option<usize>, String, usize, Vec<bool>), (Option<usize>, Option<Captured>)>;

thread_local! {
    /// Call-resolution memo: one entry per distinct (gate, caller, name,
    /// arity, type-profile) call shape. The capability walk re-encounters
    /// the same call shape many times — width guards re-resolve a call
    /// node on every guard evaluation — and each uncached scan costs
    /// O(table) with per-candidate allocations, which design-scale tables
    /// turn into the check's dominant cost.
    static RESOLVE_MEMO: RefCell<ResolveMemo> = RefCell::new(HashMap::new());
}

/// Clear the resolution memo. Values are table indices of one specific
/// `Flat`, so the memo must not outlive one check run; `codegen` resets
/// it beside the reject collector.
pub(in super::super) fn reset_memo() {
    RESOLVE_MEMO.with(|m| m.borrow_mut().clear());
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
/// The designator a call can use for this entry: the unit-scoped name's
/// last segment, `#`-stripped and case-folded. Call sites reference
/// functions by bare designator, and the same subprogram reaches the
/// table under different spellings — the declaring unit writes
/// `CORDIC_GAIN`, while a per-package visibility view registers
/// `cordic_gain#real` — so both the lookup filter and the duplicate
/// reduction must see through the decoration to the resolved name.
fn base_designator(name: &str) -> &str {
    let last = name.rsplit('\u{1f}').next().unwrap_or(name);
    last.split('#').next().unwrap_or(last)
}

fn same_function(a: &FlatFunc, b: &FlatFunc) -> bool {
    base_designator(&a.name).eq_ignore_ascii_case(base_designator(&b.name))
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

/// Whether the candidate's formal type profile accepts the actuals: a
/// `real` formal needs a real-typed actual and vice versa. This is the
/// AOT's slice of the interpreter's overload dispatch (`func_fits`
/// compares the actual's type against the formal's); width fit is
/// validated afterwards by the call-site arg checks.
fn profile_fits(f: &FlatFunc, args: &[Expr], arg_real: &dyn Fn(&Expr) -> bool) -> bool {
    args.iter().enumerate().all(|(i, arg)| {
        let formal_real = f.formal_types.get(i).map(|t| t == "real").unwrap_or(false);
        formal_real == arg_real(arg)
    })
}

/// Two-tier name lookup mirroring the interpreter's resolution order:
/// exact-arity matches first, then calls whose omitted trailing formals
/// all carry interface defaults. Each name pass (full designator, then
/// the `#`-stripped base) applies the type-profile filter and `eligible`
/// — the caller's support gate (full support for process-level lookups,
/// callee support in bodies).
fn tiered_find(
    flat: &Flat,
    name: &str,
    args: &[Expr],
    arg_real: &dyn Fn(&Expr) -> bool,
    gate: Gate,
    caller: Option<usize>,
) -> Option<usize> {
    let nargs = args.len();
    let profile: Vec<bool> = args.iter().map(arg_real).collect();
    let full = name.to_ascii_lowercase();
    let key = (gate, caller, full, nargs, profile);
    if let Some((resolved, note)) = RESOLVE_MEMO.with(|m| m.borrow().get(&key).cloned()) {
        // A cached failed lookup replays the reject note that made it
        // fail, so the WARN cause survives memoization.
        if let Some(captured) = note {
            reject::replay(captured);
        }
        return resolved;
    }
    let (resolved, note) = tiered_find_uncached(flat, name, args, arg_real, gate, caller);
    RESOLVE_MEMO.with(|m| m.borrow_mut().insert(key, (resolved, note.clone())));
    if let Some(captured) = note {
        reject::replay(captured);
    }
    resolved
}

/// The uncached scan behind [`tiered_find`]: the two name passes over the
/// table, the arity pre-filter, the type-profile filter, and the gate —
/// with cause capture around each candidate so an all-candidates-rejected
/// resolution can replay the deepest reject.
fn tiered_find_uncached(
    flat: &Flat,
    name: &str,
    args: &[Expr],
    arg_real: &dyn Fn(&Expr) -> bool,
    gate: Gate,
    caller: Option<usize>,
) -> (Option<usize>, Option<Captured>) {
    let nargs = args.len();
    let full = name.to_ascii_lowercase();
    let base = full.split('#').next().unwrap_or(&full).to_string();
    // Both sides normalize to the bare designator: a table entry is
    // unit-scoped (`pkg/tb\u{1f}name#retty`), and a call name can carry
    // the same scope (`arch\u{1f}name#retty`) when the callee is
    // architecture-local — comparing either side un-stripped can never
    // match across units.
    let entry_base = |f: &FlatFunc| -> String { base_designator(&f.name).to_ascii_lowercase() };
    let call_base = base.rsplit('\u{1f}').next().unwrap_or(&base).to_string();
    let name_matches: Vec<usize> = flat
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| f.name.to_ascii_lowercase() == full || entry_base(f) == call_base)
        .map(|(idx, _)| idx)
        .collect();
    // Only candidates that could serve this call in either tier: exact
    // arity, or omitted trailing formals with defaults. The support gate
    // (`eligible`) runs per candidate and records reject causes —
    // running it on impossible arities would pollute the cause collector
    // with rejects from functions the call could never resolve to.
    let viable: Vec<usize> = name_matches
        .iter()
        .copied()
        .filter(|&idx| {
            let f = &flat.functions[idx];
            f.arity == nargs || defaults_fit(f, nargs)
        })
        .collect();
    // Candidate scans run with cause capture: a rejected candidate
    // notes its own deep cause even though the call may resolve to a
    // different, supported overload. If NO candidate survives (the call
    // fails because its only viable callees are unsupported), the first
    // captured note is the true deepest cause and is replayed.
    let mut rejected_note = None;
    let matches: Vec<usize> = viable
        .into_iter()
        .filter(|&idx| profile_fits(&flat.functions[idx], args, arg_real))
        .filter(|&idx| {
            let (ok, captured) = reject::capture(|| match gate {
                Gate::Support => supported_function(flat, idx),
                Gate::Pass => true,
                Gate::Frame => callee_supported(flat, idx, caller.unwrap_or(0)),
            });
            if !ok {
                if rejected_note.is_none() {
                    rejected_note = captured;
                }
                return false;
            }
            true
        })
        .collect();
    let resolved = resolve_tiers(flat, nargs, matches);
    let note = if resolved.is_none() {
        rejected_note
    } else {
        None
    };
    (resolved, note)
}

/// Collapse the surviving candidates to one function: the exact-arity
/// tier first, then the defaults-tolerant tier; each tier must reduce to
/// a single function (duplicates collapse, distinct signatures are
/// ambiguous).
fn resolve_tiers(flat: &Flat, nargs: usize, matches: Vec<usize>) -> Option<usize> {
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
    None
}

#[allow(clippy::too_many_arguments)]
pub(in super::super) fn find_function(
    flat: &Flat,
    name: &str,
    args: &[Expr],
    arg_real: &dyn Fn(&Expr) -> bool,
) -> Option<usize> {
    tiered_find(flat, name, args, arg_real, Gate::Support, None)
}

/// Resolution-only lookup: the two-tier name/profile resolution with a
/// pass-through support gate. Used by passes that must know WHICH
/// function a call resolves to without running (or memoizing) the
/// capability check — e.g. the dynamic-width enforcement walk, whose
/// verdict applies to a `Flat` the check will never see.
pub(in super::super) fn resolve_call(
    flat: &Flat,
    name: &str,
    args: &[Expr],
    arg_real: &dyn Fn(&Expr) -> bool,
) -> Option<usize> {
    tiered_find(flat, name, args, arg_real, Gate::Pass, None)
}

/// Frame-aware variant of [`resolve_call`] (a self-call resolves to the
/// caller; no support walk runs).
pub(super) fn resolve_callee(
    flat: &Flat,
    name: &str,
    args: &[Expr],
    arg_real: &dyn Fn(&Expr) -> bool,
    caller: usize,
) -> Option<usize> {
    let _ = caller;
    tiered_find(flat, name, args, arg_real, Gate::Pass, None)
}

pub(super) fn find_callee(
    flat: &Flat,
    name: &str,
    args: &[Expr],
    arg_real: &dyn Fn(&Expr) -> bool,
    caller: usize,
) -> Option<usize> {
    tiered_find(flat, name, args, arg_real, Gate::Frame, Some(caller))
}

fn callee_supported(flat: &Flat, index: usize, caller: usize) -> bool {
    if index < caller {
        supported_function(flat, index)
    } else {
        // A forward call resolves through the same full check. A mutual
        // cycle (index != caller) bottoms out on the memo's in-progress
        // marker, which admits the back edge provisionally and reconciles
        // the cycle members as a unit — Rust item-level recursion between
        // distinct functions is fine. Direct self-recursion (index ==
        // caller) stays outside the subset.
        index != caller && supported_function(flat, index)
    }
}

/// The designator as the source wrote it, for diagnostics: call names carry
/// the lowerer's scope + `#<retty>` suffix (`pkg/tb\u{1f}looped#real`), and a
/// fallback message should say `looped`, not the mangled form.
pub(super) fn display_name(name: &str) -> &str {
    let base = name.rsplit('\u{1f}').next().unwrap_or(name);
    base.split('#').next().unwrap_or(base)
}
