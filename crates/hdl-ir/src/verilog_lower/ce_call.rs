//! `Expr::Call` dispatch for the const-eval engine: builtin system
//! functions, overload resolution across same-name candidates
//! (real bodies before interface stubs, width fit, scored fallback), the
//! recursive-call depth guard, and the `--trace-ce` log line. Split out of
//! `const_eval.rs` to keep both at the module-size standard.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ir::{Expr, FuncIr, ShapeBind, Stmt};
use crate::value::Value;

use super::ce_func::const_eval_func;
use super::ce_proc::eval_hidden_binds;
use super::const_eval::{ce_impl, CE_DEPTH, CE_MAX_DEPTH};

pub(super) fn ce_call(
    name: &str,
    args: &[Expr],
    shapes: &[ShapeBind],
    env: &HashMap<String, Value>,
    funcs: &HashMap<String, Vec<FuncIr>>,
    extras: &HashMap<String, Vec<Rc<FuncIr>>>,
    mut slots: Option<&mut Vec<Value>>,
) -> Option<Value> {
    // System functions usable in constant expressions.
    // lower_expr strips the `$` from system tasks, so both spellings.
    if let Some(v) = ce_builtin(name, args, env, funcs, extras, slots.as_deref_mut()) {
        return v;
    }
    let cands = ce_candidates(name, funcs, extras)?;
    let mut argv = Vec::with_capacity(args.len());
    for a in args {
        argv.push(ce_impl(a, env, funcs, extras, slots.as_deref_mut())?);
    }
    // VHDL has no implicit integer↔real conversion in overload resolution:
    // drop candidates whose declared formals cannot take the call's
    // actuals before any width-fit pass runs. Without this a
    // signed-multiply fold widens its integer result to 64 bits and the
    // widened value exactly matches a same-name `real` formal —
    // `log2(G_LUT_SIZE * C_REDUCTION)` then runs the `LOG2(real)` body on
    // an integer bit pattern and the constant never folds.
    let cands: Vec<_> = cands.into_iter().filter(|f| ce_type_ok(f, &argv)).collect();
    let cands = if cands.is_empty() {
        ce_candidates(name, funcs, extras)?
    } else {
        cands
    };
    let f = ce_pick(&cands, &argv)?;
    // Fill the omitted actuals from the recorded defaults.
    ce_fill_defaults(f, &mut argv);
    // A `real` formal's actual is an f64 bit pattern: mark it real so the
    // body's arithmetic reads the number, not the pattern as an integer
    // (Value::slice clears the marker — same boundary rule as the
    // simulator's func_frame).
    for (i, v) in argv.iter_mut().enumerate() {
        if f.args.get(i).map(|a| a.2 == "real").unwrap_or(false) && v.width() == 64 {
            v.real = true;
        }
    }
    let depth = CE_DEPTH.with(|d| d.get());
    if depth >= CE_MAX_DEPTH {
        return None; // recursive const-eval: not constant
    }
    CE_DEPTH.with(|d| d.set(depth + 1));
    // Hidden shape binds fold against the caller's frame, filtered to
    // the picked candidate's shape-bound formals.
    let binds = eval_hidden_binds(&f.hidden, shapes, env, funcs, extras, slots)?;
    let r = const_eval_func(f, &argv, &binds, env, funcs, extras);
    CE_DEPTH.with(|d| d.set(depth));
    ce_trace(name, f, &argv, &r);
    r
}

/// System functions with constant meaning (`$clog2`, `$const_idx`, VHDL
/// `type'val`/`type'pos`). `None` = not one of them (the caller tries user
/// functions); `Some(v)` = the fold result, `None` inside when the operand
/// is not constant.
fn ce_builtin(
    name: &str,
    args: &[Expr],
    env: &HashMap<String, Value>,
    funcs: &HashMap<String, Vec<FuncIr>>,
    extras: &HashMap<String, Vec<Rc<FuncIr>>>,
    mut slots: Option<&mut Vec<Value>>,
) -> Option<Option<Value>> {
    if (name == "$clog2" || name == "clog2") && args.len() == 1 {
        // A design function named `clog2` (the XPM fifo's shift-counting
        // helper) shadows the builtin; the builtin serves `$clog2` and
        // undeclared `clog2` calls only.
        let lc = name.to_ascii_lowercase();
        let user_defined = name != "$clog2"
            && (funcs
                .get(&lc)
                .is_some_and(|v| v.iter().any(|f| !is_stub_ir(f)))
                || extras
                    .get(&lc)
                    .is_some_and(|v| v.iter().any(|f| !is_stub_ir(f))));
        if !user_defined {
            let v = ce_impl(&args[0], env, funcs, extras, slots.as_deref_mut())?;
            let n = v.to_u64()?;
            return Some(Some(Value::from_u64(32, crate::math_real::clog2_ceil(n))));
        }
    }
    // ieee.math_real transcendentals: `$mathreal::<op>(args)` — the
    // simulator's real-math builtins (see the lowerer's `math_real_call`
    // and `hdl_ir::math_real_call`). Integer operands convert numerically;
    // a non-constant operand makes the call non-constant.
    if let Some(op) = name.strip_prefix("$mathreal::") {
        let xs: Vec<Option<f64>> = args
            .iter()
            .map(|a| {
                ce_impl(a, env, funcs, extras, slots.as_deref_mut()).and_then(|v| {
                    if v.real {
                        v.to_f64()
                    } else {
                        v.to_u64().map(|n| n as f64)
                    }
                })
            })
            .collect();
        return Some(crate::math_real::math_real_call(op, &xs).map(Value::from_f64));
    }
    // `$const_idx(val, i, w)`: element `i` (MSB-first) of a flat array
    // value with element width `w` — array-constant indexing
    // (`C_VERSION(0)`, `const_arr(i).field`) and record-internal array
    // reads lower to this call. Same semantics as the simulator's
    // eval_call arm.
    if name == crate::internal_names::FUNC_CONST_IDX && args.len() == 3 {
        return Some(ce_const_idx(
            &args[0], &args[1], &args[2], env, funcs, extras, slots,
        ));
    }
    // VHDL `type'val(x)` / `type'pos(x)`. 'pos zero-extends to the 32-bit
    // integer result (positions are non-negative — a narrow enum's bits
    // must not sign-extend); 'val is identity (the lower site's Resize
    // applies the prefix type's width).
    if name == crate::internal_names::FUNC_POS && args.len() == 1 {
        return Some(
            ce_impl(&args[0], env, funcs, extras, slots).map(|v| match v.to_u64() {
                Some(n) => Value::from_u64(32, n),
                None => Value::x(32),
            }),
        );
    }
    if name == crate::internal_names::FUNC_VAL && args.len() == 1 {
        return Some(ce_impl(&args[0], env, funcs, extras, slots));
    }
    None
}

/// `$const_idx(val, i, w)` fold: element `i` (MSB-first) of a flat array
/// value with element width `w`. A 64-bit element sliced out of a
/// real-marked array (a REAL table like a function-local
/// `CONSTANT … OF real`) keeps the real marker: `Value::slice` clears
/// it, and without the marker downstream arithmetic reads the f64 bits
/// as an integer. An out-of-range index yields X (the runtime arm's
/// behavior) instead of aborting on the slice arithmetic.
fn ce_const_idx(
    v_expr: &Expr,
    i_expr: &Expr,
    w_expr: &Expr,
    env: &HashMap<String, Value>,
    funcs: &HashMap<String, Vec<FuncIr>>,
    extras: &HashMap<String, Vec<Rc<FuncIr>>>,
    mut slots: Option<&mut Vec<Value>>,
) -> Option<Value> {
    let v = ce_impl(v_expr, env, funcs, extras, slots.as_deref_mut())?;
    let a = ce_impl(i_expr, env, funcs, extras, slots.as_deref_mut())?.to_u64()? as usize;
    let w = ce_impl(w_expr, env, funcs, extras, slots)?.to_u64()?.max(1) as usize;
    let total = v.width();
    Some(if total >= (a + 1) * w && a * w < total {
        let mut e = v.slice(total - 1 - a * w, total - (a + 1) * w);
        if v.real && e.width() == 64 {
            e.real = true;
        }
        e
    } else {
        Value::x(w)
    })
}

/// Candidate function bodies for `name`: the directly visible table first,
/// with the design-wide package fallback appended after it. Within the
/// pool, real bodies come before interface stubs (a stub const-evals to
/// X, which loops on forever — see the matching ordering in the
/// simulator's dispatch).
///
/// The package fallback must stay reachable even when the visible table
/// has a same-name body: the caller's `use` clauses can make a namesake
/// with a non-fitting signature visible (`work.math.log2`, the integer
/// form, while the call passes a `real`), and VHDL overload resolution
/// considers every visible declaration — the design-wide package body the
/// defining region itself uses (`float_pkg` USEs `math_real`) must remain
/// a candidate. The fit-based pick keeps a visible exact-width body ahead
/// of the fallback on ties (the pool is ordered visible-then-fallback).
fn ce_candidates<'a>(
    name: &str,
    funcs: &'a HashMap<String, Vec<FuncIr>>,
    extras: &'a HashMap<String, Vec<Rc<FuncIr>>>,
) -> Option<Vec<&'a FuncIr>> {
    let key = name.to_ascii_lowercase();
    let mut v: Vec<&'a FuncIr> = Vec::new();
    if let Some(c) = funcs.get(&key) {
        v.extend(c.iter().filter(|f| !is_stub_ir(f)));
    }
    if let Some(c) = extras.get(&key) {
        v.extend(c.iter().map(std::rc::Rc::as_ref).filter(|f| !is_stub_ir(f)));
    }
    if let Some(c) = funcs.get(&key) {
        v.extend(c.iter().filter(|f| is_stub_ir(f)));
    }
    if let Some(c) = extras.get(&key) {
        v.extend(c.iter().map(std::rc::Rc::as_ref).filter(|f| is_stub_ir(f)));
    }
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

/// Overload resolution: same-name candidates may exist (VHDL overloaded
/// subprograms, e.g. `elog2(integer)` vs `elog2(std_ulogic_vector)`).
/// Prefer the candidate whose formal count matches, then the one whose
/// formal widths fit the actual argument widths (exact match, or an
/// unconstrained/unknown formal width of 0 or 1). Without a fitting
/// candidate, the first same-arity one runs — matching the simulator's
/// runtime pick.
fn ce_pick<'a>(cands: &[&'a FuncIr], argv: &[Value]) -> Option<&'a FuncIr> {
    // Width fit is checked across ALL fitting candidates —
    // exact-arity and defaults-fit alike — exact widths before
    // wildcards: an unconstrained (w <= 1) formal must not absorb a
    // call an exact-width overload can take (a real-typed actual,
    // w64, must reach the real overload, not a same-name
    // std_ulogic_vector overload registered first).
    ce_pick_width(cands, argv, false)
        .or_else(|| ce_pick_width(cands, argv, true))
        // No candidate matched every actual width: score the rest by
        // formal fit, best first — a `(record_t, boolean, natural, …)`
        // overload stays ahead of a `(natural, string, string, …)`
        // namesake when a record actual arrives, though neither
        // matched exactly (a scalar actual folds to a width the
        // formal does not declare). A same-arity interface stub must
        // never win this scored fit against a real body: its formals
        // carry fallback widths and its body const-evals to X, so a
        // real-body call whose actual is nearer the stub's fallback
        // width would fold the constant to X (`expand("abc", 5)`
        // scored the w32 stub over the w8 real `string` formal). When
        // any real body is viable, stubs drop out of the pool; an
        // unelaborated interface (stubs only) keeps the scored pick.
        .or_else(|| ce_pick_scored(cands, argv))
        .or_else(|| ce_pick_arity(cands, argv))
        .or_else(|| ce_pick_defaults(cands, argv))
        .or_else(|| cands.first().copied())
}

/// A call whose actuals all match some candidate's declared widths (a
/// wildcard formal absorbs anything when `wild`).
fn ce_pick_width<'a>(cands: &[&'a FuncIr], argv: &[Value], wild: bool) -> Option<&'a FuncIr> {
    cands
        .iter()
        .find(|f| viable(f, argv) && width_ok(f, argv, wild))
        .copied()
}

/// Best formal-fit score among viable candidates; real bodies only when any
/// real body is viable.
fn ce_pick_scored<'a>(cands: &[&'a FuncIr], argv: &[Value]) -> Option<&'a FuncIr> {
    let has_real = cands.iter().any(|f| viable(f, argv) && !is_stub_ir(f));
    cands
        .iter()
        .filter(|f| viable(f, argv) && (has_real == !is_stub_ir(f)))
        .filter_map(|f| ce_overload_fit(f, argv).map(|c| (c, f)))
        .min_by_key(|(c, _)| *c)
        .map(|(_, f)| *f)
}

/// First candidate matching the actual count exactly.
fn ce_pick_arity<'a>(cands: &[&'a FuncIr], argv: &[Value]) -> Option<&'a FuncIr> {
    cands.iter().find(|f| f.args.len() == argv.len()).copied()
}

/// First candidate whose omitted trailing formals all carry defaults.
fn ce_pick_defaults<'a>(cands: &[&'a FuncIr], argv: &[Value]) -> Option<&'a FuncIr> {
    cands.iter().find(|f| fits_defaults(f, argv.len())).copied()
}

/// Interface-only stub: an empty body that const-evals to X.
fn is_stub_ir(f: &FuncIr) -> bool {
    match &f.body {
        Stmt::Null => true,
        Stmt::Block(ss) => ss.is_empty(),
        _ => false,
    }
}

/// A call may omit trailing actuals whose formals carry interface
/// defaults (`w : natural := 8`); the real body qualifies, the
/// interface-only spec stub does not.
fn fits_defaults(f: &FuncIr, n: usize) -> bool {
    f.args.len() > n
        && f.defaults
            .get(n..f.args.len())
            .is_some_and(|t| t.iter().all(|d| d.is_some()))
        && !matches!(&f.body, Stmt::Block(ss) if ss.is_empty())
        && !matches!(f.body, Stmt::Null)
}

/// Formal widths fit the actual argument widths (exact match, or a
/// wildcard formal of width 0/1 when `wild`).
fn width_ok(f: &FuncIr, argv: &[Value], wild: bool) -> bool {
    f.args
        .iter()
        .zip(argv.iter())
        .all(|((_, w, _), v)| *w == v.width() || (wild && *w <= 1))
}

/// Viability (exact arity or trailing defaults); checked per candidate.
fn viable(f: &FuncIr, argv: &[Value]) -> bool {
    f.args.len() == argv.len() || fits_defaults(f, argv.len())
}

/// Whether a candidate's declared formal types can legally take the call's
/// actuals: VHDL has no implicit integer↔real conversion in overload
/// resolution, so a `real`-marked actual binds only a `real` formal and a
/// non-real actual never binds one (the f64 bit pattern of an integer is
/// not a number). Type-unknown formals (Verilog, synthesized stubs) stay
/// eligible; other mismatches keep the width-fit/scoring rules below.
fn ce_type_ok(f: &FuncIr, argv: &[Value]) -> bool {
    f.args
        .iter()
        .zip(argv.iter())
        .all(|((_, _, t), v)| if t == "real" { v.real } else { !v.real })
}

/// Fill the omitted actuals from the recorded defaults.
fn ce_fill_defaults(f: &FuncIr, argv: &mut Vec<Value>) {
    for (j, d) in f.defaults.iter().enumerate().skip(argv.len()) {
        match d {
            Some(v) => {
                let w = f.args.get(j).map(|a| a.1).unwrap_or(v.width()).max(1);
                argv.push(v.clone().resize(w));
            }
            None => break,
        }
    }
}

/// `--trace-ce` log line for one picked overload.
fn ce_trace(name: &str, f: &FuncIr, argv: &[Value], r: &Option<Value>) {
    if crate::debug::TRACE_CE.load(std::sync::atomic::Ordering::Relaxed)
        && (name.starts_with("get_")
            || crate::debug::TRACE_CE_ALL.load(std::sync::atomic::Ordering::Relaxed))
    {
        eprintln!(
            "ce {name} arity={} argvw {:?} argv {:?} -> {:?} pickedw {:?} body {:.80?}",
            f.args.len(),
            argv.iter().map(|v| v.width()).collect::<Vec<_>>(),
            argv.iter().map(|v| v.to_u64()).collect::<Vec<_>>(),
            r.as_ref().map(|v| (v.width(), v.to_u64())),
            f.args.iter().map(|a| a.1).collect::<Vec<_>>(),
            f.body,
        );
    }
}

/// Score how well an overload's formals fit a call's actuals when no
/// candidate matched every width exactly (see the `Call` arm): lower fits
/// better, `None` disqualifies. A declared-numeric formal can never take a
/// multi-word array/record actual — widths beyond 64 bits are arrays or
/// records, not scalars — and other formals match by width distance, which
/// keeps a `(record_t, boolean, natural, …)` overload ahead of a
/// `(natural, string, string, …)` namesake when a record actual arrives.
/// A `real`-marked actual (an f64 bit pattern) binds only a `real` formal:
/// VHDL has no implicit integer↔real conversion in overload resolution, so
/// a same-name `integer` overload must not absorb the call and return a
/// truncated value (the design's `log2(0.098)` folded `LOG2(integer)`'s
/// truncation to 0 instead of the disk library's `LOG2(real)`).
/// Viability (exact arity or trailing defaults) is checked by the caller.
fn ce_overload_fit(f: &FuncIr, argv: &[Value]) -> Option<u64> {
    let mut cost = 0u64;
    for ((_, w, t), v) in f.args.iter().zip(argv.iter()) {
        let aw = v.width() as u64;
        if *w as u64 == aw {
            continue;
        }
        if matches!(
            t.as_str(),
            "natural" | "integer" | "positive" | "boolean" | "bit" | "character" | "real" | "time",
        ) {
            // A scalar formal cannot bind an array/record actual.
            if aw > 64 {
                return None;
            }
            // A real actual binds only a real formal (no implicit
            // integer↔real conversion in VHDL overload resolution).
            if v.real && t != "real" {
                return None;
            }
            cost += 1;
        } else {
            cost += aw.abs_diff(*w as u64);
        }
    }
    Some(cost)
}
