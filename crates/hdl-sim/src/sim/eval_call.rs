//! Call-shaped expressions: `eval_call` resolves a call name to a system
//! function (`$now`, `clog2`, the `to_*string` family, `endfile`, the
//! random family), an SV class construct (`$this`, field access,
//! `randomize`, method calls), or — failing those — a user function body
//! via `run_func`.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use std::collections::HashMap;

use super::resolve_net::resolve_net;
use super::value_util::{pack_str_value, string_of, unpack_str_value, vhdl_radix_string};
use super::Simulator;
use crate::rand;
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::{Value, V0, V1, VDASH, VU, VZ};
use hdl_ir::{Expr, ShapeBind};

/// Memo key for call-site overload resolution (`eval_call`): the call node's
/// address (stable trees only — cloned trees churn and never memoize), the
/// frame-length tag, the currently executing function (the pass-through
/// self-call guard in `func_match` depends on it), and the actual widths the
/// width-first picker sees. All of these determine `func_match_shaped`'s
/// result, so a hit is exactly what a fresh resolution would return.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CallKey {
    pub site: usize,
    pub tag: u32,
    pub cur_fn: Option<usize>,
    pub nargs: u8,
    pub widths: [u32; CALL_KEY_MAX_ARGS],
}

/// Args beyond this skip the memo (key would not fit) — calls that wide are
/// rare enough that re-resolving them costs nothing measurable.
const CALL_KEY_MAX_ARGS: usize = 8;
/// Memo size cap, mirroring the bytecode cache's `CODE_CAP`. Sized above the
/// realistic per-design working set: call-site keys are (site × frame tag ×
/// caller fn × arg widths), and a large census design with heavy overload
/// resolution settles at ~12k distinct keys — the old 4096 cap pinned the
/// map full from elaboration-time calls and silently stopped caching the
/// sim-time hot sites (18% of calls re-resolving at ~90s of sim time).
const CALL_TARGET_CAP: usize = 1 << 18;

impl Simulator {
    /// Evaluate a call expression: system functions first, then SV class
    /// constructs, then user functions. An unknown name reads X.
    /// `site` is the `Expr::Call` node (null when the call does not come from
    /// an expression node, e.g. a syscall statement).
    pub(super) fn eval_call(
        &self,
        site: *const Expr,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        if let Some(v) = self.eval_call_system(name, args, shapes, locals) {
            return v;
        }
        if let Some(v) = self.eval_class_call(name, args, locals) {
            return v;
        }
        // User-function resolution is a pure function of the key fields, so
        // memoize it per call site: the per-call lowercase allocation, hash
        // probe, and per-candidate width scan then run once per site instead
        // of once per evaluation. Skipped while tracing (the trace lives in
        // the resolution path) and for unstable trees.
        let memo = self.stable_trees.get()
            && !self.trace_dispatch
            && !self.trace_picked
            && args.len() <= CALL_KEY_MAX_ARGS
            && !site.is_null();
        let key = if memo {
            let tag = locals.map_or(0, |l| l.len() as u32 + 1);
            let mut widths = [0u32; CALL_KEY_MAX_ARGS];
            for (i, a) in args.iter().enumerate() {
                widths[i] = self.func_arg_width(a, locals) as u32;
            }
            Some(CallKey {
                site: site as usize,
                tag,
                cur_fn: self.cur_fn.get(),
                nargs: args.len() as u8,
                widths,
            })
        } else {
            None
        };
        // Copy the memo entry out before dispatching: the borrow must not
        // live across `run_func` — a nested uncached call inside the callee
        // needs `borrow_mut` and would panic ("RefCell already borrowed").
        let hit = key.and_then(|k| self.call_target.borrow().get(&k).copied());
        if let Some(hit) = hit {
            return match hit {
                Some(fi) => self.run_func(fi, args, shapes, locals),
                None => Value::x(32),
            };
        }
        let resolved = self.func_match_shaped(name, args, shapes, locals);
        // A bodiless math_real stub winning overload resolution reads X:
        // a same-named bodied design function (e.g. an integer `log2` in
        // another package) suppresses the lowerer's `$mathreal::` rewrite,
        // and the stub's exact-width real formal then beats the numeric
        // overload. `is_bodiless`'s contract — built-in names fall through
        // to the kernel implementation — applies here: evaluate natively
        // and skip the target memo (its entries are function targets).
        let stub_native = resolved.is_some_and(|fi| self.math_stub_native(fi, name, args.len()));
        if let Some(k) = key {
            if !stub_native {
                let mut map = self.call_target.borrow_mut();
                if map.len() < CALL_TARGET_CAP {
                    map.insert(k, resolved);
                }
            }
        }
        match resolved {
            Some(fi) if !stub_native => self.run_func(fi, args, shapes, locals),
            Some(_) => self.eval_math_stub_native(name, args, locals),
            None => Value::x(32),
        }
    }

    /// Whether `fi` — resolved for a call to `name` — is a bodiless
    /// interface-only stub of a kernel-implemented math_real function, in
    /// which case the call evaluates natively (see `eval_call`).
    fn math_stub_native(&self, fi: usize, name: &str, nargs: usize) -> bool {
        if !hdl_ir::is_bodiless(&self.flat.functions[fi].body) {
            return false;
        }
        let arity = match name.to_ascii_lowercase().as_str() {
            "arctan" => 1..=2,
            "sqrt" | "log" | "log2" | "log10" | "exp" | "sin" | "cos" | "tan" | "arcsin"
            | "arccos" | "arctanh" | "floor" | "ceil" | "round" | "trunc" => 1..=1,
            _ => return false,
        };
        arity.contains(&nargs)
    }

    /// Native evaluation of a bodiless math_real stub call: the same
    /// operand conversion as real binops (`operand_f64_flagged`), the
    /// same op table as the lowerer's `$mathreal::` rewrite.
    fn eval_math_stub_native(
        &self,
        name: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let op = name.to_ascii_lowercase();
        let xs: Vec<Option<f64>> = args
            .iter()
            .map(|a| {
                let v = self.eval_expr(a, locals);
                let real = self.expr_real(a, locals);
                self.operand_f64_flagged(&v, real)
            })
            .collect();
        hdl_ir::math_real_call(&op, &xs)
            .map(Value::from_f64)
            .unwrap_or_else(|| Value::x(32))
    }

    /// The system-function head of `eval_call`: `Some(value)` when `name`
    /// is a builtin, `None` to fall through to class constructs and user
    /// functions.
    /// `s'delayed(T)`: the value of signal `s` at time (now - T).
    fn eval_delayed(&self, sig_expr: &Expr, t_expr: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let sig = match sig_expr {
            hdl_ir::Expr::Sig(s) => *s as usize,
            _ => return Value::x(1),
        };
        let t = self.eval_expr(t_expr, locals).to_u64().unwrap_or(0);
        let target = self.time.saturating_sub(t);
        let mut result: Option<Value> = None;
        if let Some(hist) = self.sig_history.get(sig) {
            for &(ht, ref hv) in hist {
                if ht <= target {
                    result = Some(hv.clone());
                } else {
                    break;
                }
            }
        }
        result.unwrap_or_else(|| Value::x(1))
    }

    /// `clog2(n)`: a design function named `clog2` (the XPM fifo's
    /// shift-counting helper) shadows the builtin — the same strict-shadow
    /// rule as the to_* family: only a bodied, width-compatible body wins.
    /// Otherwise IEEE 1800-2017 20.8.1: `ceil(log2(n))`, 0 for n ≤ 1.
    fn eval_clog2(&self, name: &str, args: &[Expr], locals: Option<&Vec<Value>>) -> Option<Value> {
        if self.func_match_strict(name, args, locals).is_some() {
            return None;
        }
        let n = self.eval_expr(&args[0], locals).to_u64().unwrap_or(1);
        Some(Value::from_u64(32, hdl_ir::math_real::clog2_ceil(n)))
    }

    fn eval_call_system(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Option<Value> {
        // Unit-qualified design-function names (vhdl_lower's `unit_fn_key`)
        // must not hide the builtin arms: match on the bare designator. The
        // user-function dispatch below still sees the full name, and the
        // runtime registry carries a bare fallback for qualified entries.
        let bare = name.rsplit('\u{1f}').next().unwrap_or(name);
        use hdl_ir::internal_names::*;
        Some(match bare {
            _ if bare == FUNC_DELAYED => {
                return Some(self.eval_delayed(&args[0], &args[1], locals))
            }
            "clog2" => return self.eval_clog2(name, args, locals),
            // VHDL `type'val(x)` / `type'pos(x)`. 'pos zero-extends to the
            // 32-bit integer result — positions are non-negative, so a
            // narrow enum's stored bits must not sign-extend
            // (`VitalTableSymbolType'pos('S')` is 22, not -10). 'val keeps
            // the argument's value; the lower site's Resize applies the
            // prefix type's width.
            _ if bare == FUNC_POS && !args.is_empty() => {
                let v = self.eval_expr(&args[0], locals);
                match v.to_u64() {
                    Some(n) => Value::from_u64(32, n),
                    None => Value::x(32),
                }
            }
            _ if bare == FUNC_VAL && !args.is_empty() => self.eval_expr(&args[0], locals),
            // `real'image(x)`: LRM 14.1 exponent format, unlike the plain
            // rendering of `to_string(real)` / string `&` (see
            // `attr_image_expr` in the VHDL lowerer).
            _ if bare == FUNC_REAL_IMAGE && !args.is_empty() => {
                self.eval_real_image(&args[0], locals)
            }
            // `time'image(x)` / physical'type'image(x): renders the
            // base-unit value with a unit suffix via the shared `fmt_time`
            // formatter, unlike the raw integer the plain `ToString` path
            // prints (see `attr_image_expr` in the VHDL lowerer).
            _ if bare == FUNC_PHYS_IMAGE && !args.is_empty() => {
                self.eval_phys_image(&args[0], locals)
            }
            "unsigned" | "signed" => self.eval_expr(&args[0], locals),
            // std.standard `now` — current simulation time in fs.
            _ if bare == FUNC_NOW => Value::from_u64(64, self.time),
            // `$const_idx(val, i, w)`: element `i` (MSB-first) of a flat
            // constant array value with element width `w`.
            _ if bare == FUNC_CONST_IDX && args.len() == 3 => self.eval_const_idx(args, locals),
            // Array size: `$array_size(arr)` (foreach) or `q.size()`.
            _ if bare == FUNC_ARRAY_SIZE => {
                if let Some(Expr::Sig(sig)) = args.first() {
                    let sig = *sig as FlatSigId;
                    let n = self.mems.get(sig as usize).map_or(0, |m| m.len());
                    Value::from_u64(32, n as u64)
                } else {
                    Value::x(32)
                }
            }
            "to_hstring" | "to_ostring" | "to_bstring" | "to_string" if !args.is_empty() => {
                self.eval_to_string_family(bare, args, shapes, locals)
            }
            "time" | "realtime" => Value::from_u64(64, self.time),
            // std.textio `endfile(f)`: peek at the file position (stdin: no EOF).
            "endfile" => self.eval_endfile(args, locals),
            "random" | "urandom" => Value::from_u64(32, self.next_random() as u64),
            // $urandom_range(max) -> 0..=max, $urandom_range(min, max).
            "urandom_range" => self.eval_urandom_range(args, locals),
            // Resolved-net driver merge (Verilog `wand`/`wor`/`tri*`): the
            // lowerer folds all of a net's continuous drivers into one
            // `$resolve_*(d1, ..., dn, default)` call — the last argument is
            // the pull/idle value (z, or the pullup/pulldown/tri0/tri1 bit).
            _ if [FUNC_RESOLVE_WAND, FUNC_RESOLVE_WOR, FUNC_RESOLVE_TRI].contains(&bare) => {
                let vals: Vec<Value> = args.iter().map(|a| self.eval_expr(a, locals)).collect();
                resolve_net(name, &vals)
            }
            // ieee.math_real transcendentals: `$mathreal::<op>(args)` —
            // the simulator's real-math builtins (see the lowerer's
            // `math_real_call` and `hdl_ir::math_real_call`).
            name if name.starts_with(NS_MATHREAL) => {
                self.eval_math_real(&name[NS_MATHREAL.len()..], args, locals)
            }
            // VHDL-2008 std.standard MINIMUM/MAXIMUM — see `sim/eval_minmax`.
            bare if args.len() == 2 && Self::is_min_max_name(bare) => {
                self.eval_min_max_call(name, args, shapes, locals)
            }
            _ => return None,
        })
    }

    /// `$mathreal::<op>(args)`: ieee.math_real transcendentals (bodiless
    /// in the embedded spec) — evaluated natively so expressions fold
    /// like a real simulator. Integer operands convert numerically; an
    /// unknown operand or an out-of-domain result reads X.
    /// `$real_image(x)` (`real'image`): LRM 14.1 exponent format.
    fn eval_real_image(&self, arg: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_expr(arg, locals);
        match v.to_f64() {
            Some(f) => pack_str_value(&super::image::format_real_image(f)),
            None => pack_str_value("x"),
        }
    }

    /// `$phys_image(x)` (`time'image` and other physical types): renders
    /// the base-unit value with a human-readable unit suffix via the
    /// shared `hdl_ir::fmt_time` formatter (`1.25ns`, not `1250000`).
    fn eval_phys_image(&self, arg: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_expr(arg, locals);
        match v.to_u64() {
            Some(fs) => pack_str_value(&hdl_ir::fmt_time(fs)),
            None => pack_str_value("x"),
        }
    }

    fn eval_math_real(&self, op: &str, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let xs: Vec<Option<f64>> = args
            .iter()
            .map(|a| {
                let v = self.eval_expr(a, locals);
                if v.real {
                    v.to_f64()
                } else {
                    v.to_u64().map(|n| n as f64)
                }
            })
            .collect();
        hdl_ir::math_real_call(op, &xs)
            .map(Value::from_f64)
            .unwrap_or_else(|| Value::x(32))
    }

    /// `$const_idx(val, i, w)`: element `i` (MSB-first) of a flat constant
    /// array value with element width `w`.
    fn eval_const_idx(&self, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_expr(&args[0], locals);
        let a = self.eval_expr(&args[1], locals).to_u64().unwrap_or(0) as usize;
        let w = self
            .eval_expr(&args[2], locals)
            .to_u64()
            .unwrap_or(1)
            .max(1) as usize;
        let total = v.width();
        if total >= (a + 1) * w && a * w < total {
            let mut r = v.slice(total - 1 - a * w, total - (a + 1) * w);
            // An element of a real-marked blob is itself a real-marked
            // blob (array-of-real constants; an array-of-record element
            // whose field then selects an f64 — the field's Sel needs the
            // element's marker to fire the 64-bit-slice rule). The blob
            // mark only exists when every part was real, so propagating
            // cannot mislabel a mixed record.
            if v.real {
                r.real = true;
            }
            r
        } else {
            Value::x(w)
        }
    }

    /// std.textio `endfile(f)`: peek at the file position (stdin: no EOF).
    fn eval_endfile(&self, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let path = args
            .first()
            .map(|a| string_of(&self.eval_expr(a, locals)))
            .unwrap_or_default();
        if path == "stdin" {
            return Value::from_u64(1, 0);
        }
        let pos = self.textio_pos.borrow().get(&path).copied().unwrap_or(0);
        let total = std::fs::read_to_string(&path)
            .map(|t| t.lines().count())
            .unwrap_or(0);
        Value::from_u64(1, if pos >= total { 1 } else { 0 })
    }

    /// `$urandom_range(max)` -> 0..=max, `$urandom_range(min, max)`.
    fn eval_urandom_range(&self, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let arg = |i: usize| self.eval_expr(&args[i], locals).to_u64().unwrap_or(0) as i64;
        let (lo, hi) = match args.len() {
            1 => (0, arg(0)),
            2 => (arg(0), arg(1)),
            _ => return Value::x(32),
        };
        match self.urandom_range(lo, hi) {
            Some(v) => Value::from_u64(32, v as u32 as u64),
            None => Value::x(32),
        }
    }

    /// VHDL-2008 string functions: to_hstring/to_ostring/to_bstring give
    /// radix digits (uppercase, 'X' for unknown nibbles); to_string of a
    /// 1-bit value is its char, of a byte-multiple value its bytes.
    fn eval_to_string_family(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        // A user-declared overload shadows the built-in for calls it
        // can bind (LRM 1076 §11.3 — a locally declared homograph
        // hides the implicitly declared one): a design's own
        // `to_string(integer)` must reach the user body, not the
        // per-bit built-in rendering. Strict binding rejects the
        // steals that would break this — bodiless spec stubs (e.g.
        // ieee_proposed's decl-only to_* family) and
        // width-incompatible candidates fall through to the
        // built-in.
        if let Some(fi) = self.func_match_strict(name, args, locals) {
            return self.run_func(fi, args, shapes, locals);
        }
        let v = self.eval_expr(&args[0], locals);
        let s = match name {
            "to_hstring" => vhdl_radix_string(&v, 16),
            "to_ostring" => vhdl_radix_string(&v, 8),
            "to_bstring" => vhdl_radix_string(&v, 2),
            _ => {
                // VHDL to_string of a real: decimal; of a vector: one
                // char per bit.
                if self.expr_real(&args[0], locals) {
                    match v.to_f64() {
                        Some(f) => format!("{}", f),
                        None => "x".to_string(),
                    }
                } else if v.width() == 1 {
                    match v.bits()[0] {
                        V0 => "0".to_string(),
                        V1 => "1".to_string(),
                        VZ => "Z".to_string(),
                        VDASH => "-".to_string(),
                        _ => "X".to_string(),
                    }
                } else {
                    // Bits are stored LSB-first; to_string spells them
                    // MSB-first (LRM 16.6.2: to_string(x"AB") is "10101011").
                    v.bits()
                        .iter()
                        .rev()
                        .map(|&b| match b {
                            V0 => '0',
                            V1 => '1',
                            VZ => 'Z',
                            VDASH => '-',
                            VU => 'U',
                            _ => 'X',
                        })
                        .collect()
                }
            }
        };
        pack_str_value(&s)
    }

    /// SV class constructs in call form: `$this`, field writes/reads,
    /// `randomize`, and method calls — each keyed by a `$name::` prefix.
    fn eval_class_call(
        &self,
        name: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<Value> {
        use hdl_ir::internal_names::*;
        if name == FUNC_THIS {
            return Some(Value::from_u64(64, self.cur_obj.get()));
        }
        // Field write `obj.field = v` (expression form, works in functions too).
        if let Some(rest) = name.strip_prefix(NS_SETF) {
            return Some(self.eval_setf_field(rest, args, locals));
        }
        // `c.randomize()` — solve rand-field domains + constraints, write the
        // object's fields, return 1 on success / 0 on failure.
        if let Some(rest) = name.strip_prefix(NS_RANDOMIZE) {
            return Some(self.eval_randomize_fields(rest, args, locals));
        }
        if let Some(rest) = name.strip_prefix(NS_GETF) {
            return Some(self.eval_getf_field(rest, args, locals));
        }
        if let Some(rest) = name.strip_prefix(NS_METHOD) {
            return Some(self.eval_method_call(rest, args, locals));
        }
        None
    }

    /// `$setf::C::field@lsb,w(obj, v)` — write `v` into the object's field
    /// layout slot; evaluates to 1.
    fn eval_setf_field(&self, rest: &str, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let (cnf, lw) = rest.split_once('@').unwrap_or((rest, "0,1"));
        let cn = cnf.split("::").next().unwrap_or("");
        let mut it = lw.split(',');
        let lsb = it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
        let w = it
            .next()
            .and_then(|x| x.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        if args.len() >= 2 {
            let handle = self
                .eval_expr(&args[0], locals)
                .to_u64()
                .unwrap_or(u64::MAX);
            let v = self.eval_expr(&args[1], locals).resize(w);
            self.write_field(cn, handle, lsb, w, &v);
        }
        Value::from_u64(32, 1)
    }

    /// `$randomize::C@layout(obj, spec)` — solve the spec against the rand
    /// field layout, write the fields, report success.
    fn eval_randomize_fields(
        &self,
        rest: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let (cn, lay) = rest.split_once('@').unwrap_or((rest, ""));
        let mut layout: HashMap<String, (usize, usize)> = HashMap::new();
        for ent in lay.split(';') {
            if let Some((n, lw)) = ent.split_once('=') {
                let mut it = lw.split(',');
                let lsb = it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
                let w = it
                    .next()
                    .and_then(|x| x.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                layout.insert(n.to_string(), (lsb, w));
            }
        }
        if args.len() >= 2 {
            let handle = self
                .eval_expr(&args[0], locals)
                .to_u64()
                .unwrap_or(u64::MAX);
            let spec = unpack_str_value(&self.eval_expr(&args[1], locals));
            let sols = self.with_rng(|r| rand::solve_spec(r, &spec, 4096));
            match sols {
                Ok(sols) => {
                    for (n, val) in sols {
                        if let Some(&(lsb, w)) = layout.get(&n) {
                            let v = Value::from_u64(w, val as u64).resize(w);
                            self.write_field(cn, handle, lsb, w, &v);
                        }
                    }
                    Value::from_u64(32, 1)
                }
                Err(_) => Value::from_u64(32, 0),
            }
        } else {
            Value::from_u64(32, 0)
        }
    }

    /// `$getf::C::field@lsb,w(obj)` — read the field's value.
    fn eval_getf_field(&self, rest: &str, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let (cnf, lw) = rest.split_once('@').unwrap_or((rest, "0,1"));
        let cn = cnf.split("::").next().unwrap_or("");
        let mut it = lw.split(',');
        let lsb = it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
        let w = it
            .next()
            .and_then(|x| x.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        let handle = args
            .first()
            .map(|a| self.eval_expr(a, locals).to_u64().unwrap_or(u64::MAX))
            .unwrap_or(u64::MAX);
        self.read_field(cn, handle, lsb, w)
    }

    /// `c.m(args)` in expression position; funcs are keyed `C::m`.
    fn eval_method_call(&self, rest: &str, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        if let Some(fi) = self.func_match(rest, args.get(1..).unwrap_or(&[]), locals) {
            let obj = args
                .first()
                .map(|a| self.eval_expr(a, locals).to_u64().unwrap_or(u64::MAX))
                .unwrap_or(u64::MAX);
            let saved = self.cur_obj.replace(obj);
            let out = self.run_func(fi, &args[1..], &[], locals);
            self.cur_obj.set(saved);
            return out;
        }
        Value::x(32)
    }
}
