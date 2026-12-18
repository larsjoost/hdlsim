//! Overload resolution: `func_match` picks the subprogram body a call
//! site binds to — width-first over bodied candidates, type hints from
//! `Signed`-marked actuals, arity/default fallback tiers, the
//! pass-through self-call guard, and the `--trace-dispatch`/
//! `--trace-picked` dumps. Execution lives in `sim/funcs.rs`.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use hdl_ir::value::Value;
use hdl_ir::{Expr, ShapeBind, Stmt};

use super::Simulator;

impl Simulator {
    /// Execute function `fi` with the given argument expressions; returns
    /// slot 0 (the function-name slot, i.e. the return value). Shared by
    /// plain calls and class method calls.
    /// Resolve a name to one function. Overloads share a bare name. Among
    /// the candidates a call fits (exact formal count, or every omitted
    /// trailing formal carries an interface default), prefer the one whose
    /// provided-formal widths match the actual widths — width is the only
    /// type signal, and it is what separates `conv_float(integer)` from
    /// `conv_float(real)` (`real(x)` lowers to a w64 expression). Then an
    /// exact formal-count match (VHDL likewise prefers the overload that
    /// binds without default values), then any fitting candidate, then the
    /// first-registered one — a width-mismatched argument reads X rather
    /// than failing.
    pub(super) fn func_match(
        &self,
        name: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<usize> {
        self.func_match_impl(name, args, &[], locals, true)
    }

    /// [`Self::func_match`] with the call site's shape binds — a bind on
    /// formal j is evidence the actual is a shaped vector object, which
    /// only an unconstrained-formal candidate can legally take (LRM
    /// implicit-conversion rules); those candidates win the width ties.
    pub(super) fn func_match_shaped(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Option<usize> {
        self.func_match_impl(name, args, shapes, locals, true)
    }

    /// Strict overload binding for built-in shadowing decisions (the to_*
    /// family): only a bodied candidate whose formals take the actuals by
    /// width wins. The arity-only last-resort tiers exist so user dispatch
    /// always has something to run; when deciding whether a user homograph
    /// shadows a built-in, a width-incompatible or bodiless candidate must
    /// not steal the call — `to_string(2.5)` with only a user
    /// `to_string(integer)` declared is the built-in's real rendering, not
    /// the user body (LRM 1076 §11.3 hides only the implicit declaration
    /// with the same signature).
    pub(super) fn func_match_strict(
        &self,
        name: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<usize> {
        self.func_match_impl(name, args, &[], locals, false)
    }

    fn func_match_impl(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
        last_resort: bool,
    ) -> Option<usize> {
        let nargs = args.len();
        // VHDL identifiers are case-insensitive (LRM 1076 §15.2); the table
        // is keyed lowercase so a `ROUND(signed)` body answers a `round(...)`
        // call site. The lowerer's table is keyed the same way.
        let cands_map = self.funcs.get(&name.to_ascii_lowercase())?;
        if last_resort && cands_map.len() == 1 {
            return Some(cands_map[0]);
        }
        let cands = self.func_ordered_candidates(cands_map, last_resort)?;
        // A math_real builtin called with all-real actuals resolves to the
        // real interface stub (evaluated natively by `eval_call`), unless a
        // bodied candidate takes a real formal — a user `sqrt(real)`
        // shadows the builtin, same as it suppresses the lowerer's
        // `$mathreal::` rewrite. Without this, a bodied complex overload
        // (math_complex's SQRT) wins the width tie and reads the 64-bit
        // real argument as a packed complex.
        if last_resort {
            if let Some(i) = self.math_real_stub_pick(name, nargs, args, locals) {
                return Some(i);
            }
        }
        let fitting: Vec<usize> = cands
            .iter()
            .copied()
            .filter(|&i| self.func_fits(i, nargs))
            .collect();
        let typed: Vec<usize> = fitting
            .iter()
            .copied()
            .filter(|&i| self.func_type_ok(i, args, shapes))
            .collect();
        let picked = if last_resort {
            self.func_pick_in(&typed, nargs, args, locals)
                .or_else(|| self.func_pick_in(&fitting, nargs, args, locals))
                .or_else(|| {
                    cands
                        .iter()
                        .copied()
                        .find(|&i| self.flat.functions[i].arity == nargs)
                })
                .or_else(|| cands.iter().copied().find(|&i| self.func_fits(i, nargs)))
                .unwrap_or(cands[0])
        } else {
            // Strict: a width-compatible bodied candidate or nothing.
            self.func_pick_width_in(&typed, args, locals)
                .or_else(|| self.func_pick_width_in(&fitting, args, locals))?
        };
        let picked = self.func_skip_pass_through(picked, &cands, args, shapes, locals, last_resort);
        if self.trace_dispatch {
            self.func_trace_dispatch(name, nargs, picked, &cands, args, locals);
        }
        Some(picked)
    }

    /// Pick the bodiless math_real stub for `name` when the call is a
    /// math_real builtin whose actuals are all real values and no bodied
    /// overload takes a `real` formal (a user overload shadows the
    /// builtin). `None` leaves ordinary width-first resolution in charge.
    /// The stub is searched in the whole flat pool: the name registry drops
    /// a stub when a bodied same-arity overload exists, so the complex
    /// SQRT would otherwise hide the real one.
    fn math_real_stub_pick(
        &self,
        name: &str,
        nargs: usize,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<usize> {
        let op = name.to_ascii_lowercase();
        let arity = match op.as_str() {
            "arctan" => 1..=2,
            "sqrt" | "log" | "log2" | "log10" | "exp" | "sin" | "cos" | "tan" | "arcsin"
            | "arccos" | "arctanh" | "floor" | "ceil" | "round" | "trunc" => 1..=1,
            _ => return None,
        };
        if !arity.contains(&nargs) || args.is_empty() {
            return None;
        }
        // All actuals must be real values. Frame slots carry no static type
        // metadata, so evaluate call-free argument trees and read the
        // value's real flag (a call argument keeps the static query —
        // evaluating it twice would double side effects like $random).
        let all_real = args.iter().all(|a| {
            if matches!(a, Expr::Real(_)) {
                return true;
            }
            let mut calls = Vec::new();
            a.collect_call_names(&mut calls);
            if !calls.is_empty() {
                return self.expr_real(a, locals);
            }
            let v = self.eval_expr(a, locals);
            v.real && v.width() == 64
        });
        if !all_real {
            return None;
        }
        self.math_real_stub_cached(&op)
    }

    /// The pool-derived half of [`Self::math_real_stub_pick`], memoized per
    /// lowercased name in `math_stub_cache` (`flat.functions` is fixed once
    /// simulation starts): `Some(stub fn id)` when a bodiless math_real
    /// interface stub with a real formal exists and no bodied same-name
    /// overload takes a real formal, `None` otherwise. Rescanning the whole
    /// pool with a heap lowercase per name on every call measured ~30% of
    /// census sim time in string traffic; a user body taking a real formal
    /// shadows the builtin.
    fn math_real_stub_cached(&self, op: &str) -> Option<usize> {
        if let Some(hit) = self.math_stub_cache.borrow().get(op) {
            return *hit;
        }
        let mut stub = None;
        let mut shadowed = false;
        for (i, f) in self.flat.functions.iter().enumerate() {
            if !f
                .name
                .rsplit('\u{1f}')
                .next()
                .is_some_and(|seg| seg.eq_ignore_ascii_case(op))
                || !f.formal_types.first().is_some_and(|t| t == "real")
            {
                continue;
            }
            if hdl_ir::is_bodiless(&f.body) {
                if stub.is_none() {
                    stub = Some(i);
                }
            } else {
                shadowed = true;
            }
        }
        let pick = if shadowed { None } else { stub };
        self.math_stub_cache
            .borrow_mut()
            .insert(op.to_string(), pick);
        pick
    }

    /// Candidate pool after the stub rules: real bodies first, interface
    /// stubs last (strict binding drops the stubs entirely).
    fn func_ordered_candidates(
        &self,
        cands_map: &[usize],
        last_resort: bool,
    ) -> Option<Vec<usize>> {
        // Interface-only stubs (spec declarations whose body never landed —
        // e.g. the built-in ieee.math_real spec) must never win a width tie
        // against a real body: they execute as empty bodies returning X,
        // which callers loop on forever. Try real bodies first; stubs are a
        // last resort.
        let is_stub_fn = |i: usize| hdl_ir::is_bodiless(&self.flat.functions[i].body);
        let mut ordered: Vec<usize> = cands_map
            .iter()
            .copied()
            .filter(|&i| !is_stub_fn(i))
            .collect();
        ordered.extend(cands_map.iter().copied().filter(|&i| is_stub_fn(i)));
        // Strict binding never executes a bodiless spec stub — drop it from
        // the candidate pool entirely (the built-in serves the call).
        if !last_resort {
            ordered.retain(|&i| !is_stub_fn(i));
            if ordered.is_empty() {
                return None;
            }
        }
        Some(ordered)
    }

    fn func_fits(&self, i: usize, nargs: usize) -> bool {
        let f = &self.flat.functions[i];
        f.arity == nargs
            || (f.arity > nargs
                && f.defaults
                    .get(nargs..f.arity)
                    .is_some_and(|t| t.iter().all(|d| d.is_some())))
    }

    /// Width agreement on the provided actuals; formal width <= 1 is
    /// unconstrained/unknown and fits anything. A Sig id resolves in the
    /// caller's locals first (function slots), then global signals; an id
    /// in neither must not panic — it counts as width-unknown.
    pub(super) fn func_arg_width(&self, a: &Expr, locals: Option<&Vec<Value>>) -> usize {
        match a {
            Expr::Sig(s)
                if locals.is_none_or(|l| (*s as usize) >= l.len())
                    && (*s as usize) >= self.flat.signals.len() =>
            {
                0
            }
            // An index over a mem-backed signal reads one row (`Idx` on a
            // memory yields the word, not a bit). The general
            // `expr_width`'s 1-wide fallback is the bit-read assumption
            // for plain vectors; here it would bind an
            // unconstrained-formal overload (formal width 1 is a
            // wildcard) over an exact-width one — `f_i(2) / 2` reached
            // the `signed` divide instead of the `decimal_t` divide.
            // `SignalIr::width` is the row width for a mem-backed signal
            // (total = width × mem depth).
            Expr::Idx { e, .. } => match e.as_ref() {
                Expr::Sig(s)
                    if locals.is_none_or(|l| (*s as usize) >= l.len())
                        && (*s as usize) < self.flat.signals.len() =>
                {
                    self.flat.signals[*s as usize].width.max(1)
                }
                _ => self.expr_width(a, locals),
            },
            _ => self.expr_width(a, locals),
        }
    }

    /// Exact width first: an unconstrained (w <= 1) formal is a wildcard
    /// that must not absorb a call an exact-width overload can take —
    /// `conv_float(real_arg)` must reach the w64 real overload, not the
    /// w1 std_ulogic_vector overload that then recurses through
    /// bit-identical type conversions.
    fn func_width_exact(&self, i: usize, args: &[Expr], locals: Option<&Vec<Value>>) -> bool {
        let f = &self.flat.functions[i];
        args.iter()
            .enumerate()
            .all(|(j, a)| matches!(f.slots.get(j + 1), Some(&fw) if fw == self.func_arg_width(a, locals)))
    }

    fn func_width_wild(&self, i: usize, args: &[Expr], locals: Option<&Vec<Value>>) -> bool {
        let f = &self.flat.functions[i];
        args.iter()
            .enumerate()
            .all(|(j, a)| match f.slots.get(j + 1) {
                Some(&fw) => fw == self.func_arg_width(a, locals) || fw <= 1,
                None => true,
            })
    }

    /// A conversion-marked actual carries the declared type of the value
    /// it wraps: `signed(data)` lowers to `Expr::Signed` (bit-identical),
    /// the same signal VHDL overload resolution keys on. Same-width
    /// unconstrained overloads (`signed`/`unsigned`/`std_ulogic_vector`,
    /// all w1) are told apart only by the formal's declared type
    /// (`FlatFunc::formal_types`) — widths tie, and picking a wrong one
    /// lets the delegating overload bodies recurse forever
    /// (`conv_float_phase(signed(data))` re-entering the
    /// std_ulogic_vector overload). Prefer candidates whose formals match
    /// every hint; fall back to the width-only rules when none does
    /// (unknown formal types, or the hinted overload is not registered).
    fn func_arg_hint(a: &Expr) -> Option<&'static str> {
        match a {
            Expr::Signed(_) | Expr::Resize { signed: true, .. } => Some("signed"),
            _ => None,
        }
    }

    fn func_type_ok(&self, i: usize, args: &[Expr], shapes: &[ShapeBind]) -> bool {
        let f = &self.flat.functions[i];
        args.iter().enumerate().all(|(j, a)| {
            // The actual's recorded type mark: the shape bind's mark when
            // one exists, else — for a function-result actual — the
            // callee's return type (LRM 8.6): the call result carries no
            // recorded object, so its VHDL type mark is the callee's
            // return type, and `conv_float(float_to_std_ulogic_vector(q,
            // w))` must bind the `std_ulogic_vector` overload, not the
            // same-width `integer` one. Recorded only when every overload
            // of the callee returns the same type — the callee's own
            // resolution is not known here.
            let mut mark = shapes
                .iter()
                .find(|b| b.formal == j)
                .map(|b| b.ty.clone())
                .unwrap_or_default();
            if mark.is_empty() {
                mark = self.func_call_ret_mark(a);
            }
            // Bare-name comparison: a selected-name actual mark
            // (`work.pkg.complex_array_t`) and the callee's bare formal
            // type (`complex_array_t`, written inside the package) are the
            // same type — the exact compare eliminated every candidate and
            // the runtime fell back to an arbitrary last-resort pick.
            if !mark.is_empty()
                && !f.formal_types.get(j).is_none_or(|t| {
                    t.is_empty()
                        || bare_type_name(t).eq_ignore_ascii_case(bare_type_name(&mark))
                        || t.eq_ignore_ascii_case(&mark)
                })
            {
                return false;
            }
            // A `signed` hint covers the integer family too: an
            // integer-typed actual lowers `Signed`-marked (bit-identical)
            // and must prefer the `integer` formal over a same-width
            // `std_ulogic_vector` formal, which no integer actual can
            // bind implicitly (LRM 1076 §9.3.5 — no implicit conversion).
            // The integer SUBTYPES (`positive`, `natural`) are the same
            // family (LRM 5.2.5 — a subtype has its base's type), so an
            // integer actual binds them: `f(x, W => G_WIDTH)` with a
            // `positive` formal must not lose every integer-family
            // candidate to the hint gate.
            if let Some(h) = Self::func_arg_hint(a) {
                if !f.formal_types.get(j).is_none_or(|t| {
                    t.is_empty()
                        || t == h
                        || (h == "signed"
                            && matches!(t.as_str(), "integer" | "positive" | "natural"))
                }) {
                    return false;
                }
            }
            true
        })
    }

    /// A function-result actual's return type mark (`Expr::Call`): the
    /// common return type of every visible overload of the callee, or
    /// empty when the callee is unknown or its overloads disagree.
    fn func_call_ret_mark(&self, a: &Expr) -> String {
        let Expr::Call { name, .. } = a else {
            return String::new();
        };
        let Some(cands) = self.funcs.get(&name.to_ascii_lowercase()) else {
            return String::new();
        };
        let mut ret: Option<&str> = None;
        for &i in cands {
            let t = self.flat.functions[i].ret_ty.as_str();
            match ret {
                None => ret = Some(t),
                Some(r) if r.eq_ignore_ascii_case(t) => {}
                _ => return String::new(),
            }
        }
        ret.unwrap_or_default().to_ascii_lowercase()
    }

    fn func_pick_width_in(
        &self,
        pool: &[usize],
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<usize> {
        pool.iter()
            .copied()
            .find(|i| self.func_width_exact(*i, args, locals))
            .or_else(|| {
                pool.iter()
                    .copied()
                    .find(|i| self.func_width_wild(*i, args, locals))
            })
    }

    fn func_pick_in(
        &self,
        pool: &[usize],
        nargs: usize,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<usize> {
        self.func_pick_width_in(pool, args, locals)
            .or_else(|| {
                pool.iter()
                    .copied()
                    .find(|&i| self.flat.functions[i].arity == nargs)
            })
            .or_else(|| pool.iter().copied().find(|&i| self.func_fits(i, nargs)))
    }

    /// A self-call that passes a formal through UNCHANGED — the body
    /// lowered `f(unsigned(x))` to `f(Sig(x))` (bit-identical type
    /// conversion) or `f(signed(x))` to `f(Signed(Sig(x)))` — receives
    /// the same value every time and can never make progress: it
    /// recurses to the depth guard. Overload families with same-width
    /// unconstrained formals (`conv_float(signed)` vs
    /// `conv_float(unsigned)`, both w1) hit exactly this. Dispatch to
    /// the next fitting candidate instead of the executing function.
    /// (Strict binding skips this: it never picks the arity-tier
    /// delegating bodies the rule exists for.)
    fn func_skip_pass_through(
        &self,
        picked: usize,
        cands: &[usize],
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
        last_resort: bool,
    ) -> usize {
        let nargs = args.len();
        if !(last_resort && Some(picked) == self.cur_fn.get()) {
            return picked;
        }
        // A formal passed through a bare `Sig` or through the
        // bit-identical `Signed` marker reaches this function with the
        // same value every time — unwrap both to the slot id.
        let pass_through = match args {
            [Expr::Sig(s)] => Some(*s),
            [Expr::Signed(inner)] => match inner.as_ref() {
                Expr::Sig(s) => Some(*s),
                _ => None,
            },
            _ => None,
        };
        match pass_through {
            Some(s) if locals.is_some_and(|l| (s as usize) < l.len()) => {
                let alts: Vec<usize> = cands
                    .iter()
                    .copied()
                    .filter(|j| *j != picked && self.func_fits(*j, nargs))
                    .collect();
                let typed_alts: Vec<usize> = alts
                    .iter()
                    .copied()
                    .filter(|j| self.func_type_ok(*j, args, shapes))
                    .collect();
                self.func_pick_in(&typed_alts, nargs, args, locals)
                    .or_else(|| self.func_pick_in(&alts, nargs, args, locals))
                    .unwrap_or(picked)
            }
            _ => picked,
        }
    }

    fn func_trace_dispatch(
        &self,
        name: &str,
        nargs: usize,
        picked: usize,
        cands: &[usize],
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) {
        fn find_span(s: &Stmt) -> Option<(u32, u32)> {
            match s {
                Stmt::Spanned { span, .. } => Some((span.file.0, span.start)),
                Stmt::Block(ss) => ss.iter().find_map(find_span),
                _ => None,
            }
        }
        let sp = find_span(&self.flat.functions[picked].body);
        let caller = self
            .cur_fn
            .get()
            .map(|i| self.flat.functions[i].name.clone())
            .unwrap_or_else(|| "<proc>".to_string());
        eprintln!(
            "dispatch {name} nargs={nargs} -> {} (caller {caller}, cands {:?}, sigs [{}], argw {:?}, span {:?})",
            picked,
            cands,
            cands.iter()
                .map(|&i| {
                    let f = &self.flat.functions[i];
                    format!(
                        "{} ar{} ret{} {}",
                        f.name,
                        f.arity,
                        f.ret_width,
                        f.slots.iter()
                            .map(|w| w.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
                .collect::<Vec<_>>()
                .join(" | "),
            args.iter()
                .map(|a| self.func_arg_width(a, locals))
                .collect::<Vec<_>>(),
            sp,
        );
        // --trace-picked: dump the picked body (Debug) for the
        // first few picks per name — identifies which overload a hot
        // call site binds to without flooding multi-million-line logs.
        if self.trace_picked {
            self.func_trace_picked(name, picked);
        }
    }

    fn func_trace_picked(&self, name: &str, picked: usize) {
        use std::cell::RefCell;
        use std::collections::HashMap;
        thread_local! {
            static PICKED: RefCell<HashMap<(String, usize), u32>> =
                RefCell::new(HashMap::new());
        }
        let dump = PICKED.with(|m| {
            let mut m = m.borrow_mut();
            let n = m.entry((name.to_ascii_lowercase(), picked)).or_insert(0);
            *n += 1;
            *n <= 1
        });
        if dump {
            let body = format!("{:?}", self.flat.functions[picked].body);
            eprintln!(
                "picked {name} #{picked} body {}",
                &body[..body.len().min(900)]
            );
        }
    }
}

/// The bare (unqualified) segment of a VHDL type mark: `work.pkg.arr_t`
/// and `arr_t` denote the same declared type, and the runtime's formal
/// marks are the callee-context spellings.
fn bare_type_name(ty: &str) -> &str {
    ty.rsplit('.').next().unwrap_or(ty)
}
