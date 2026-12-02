//! Call-shaped expressions: `eval_call` resolves a call name to a system
//! function (`$now`, `clog2`, the `to_*string` family, `endfile`, the
//! random family), an SV class construct (`$this`, field access,
//! `randomize`, method calls), or — failing those — a user function body
//! via `run_func`.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use std::collections::HashMap;

use super::value_util::{pack_str_value, string_of, unpack_str_value, vhdl_radix_string};
use super::Simulator;
use crate::rand;
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::{is_xz, Value, V0, V1, VDASH, VU, VX, VZ};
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
/// Memo size cap, mirroring the bytecode cache's `CODE_CAP`.
const CALL_TARGET_CAP: usize = 4096;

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
        if let Some(k) = key {
            let mut map = self.call_target.borrow_mut();
            if map.len() < CALL_TARGET_CAP {
                map.insert(k, resolved);
            }
        }
        match resolved {
            Some(fi) => self.run_func(fi, args, shapes, locals),
            None => Value::x(32),
        }
    }

    /// The system-function head of `eval_call`: `Some(value)` when `name`
    /// is a builtin, `None` to fall through to class constructs and user
    /// functions.
    fn eval_call_system(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Option<Value> {
        Some(match name {
            "clog2" => {
                let v = self.eval_expr(&args[0], locals);
                let n = v.to_u64().unwrap_or(1);
                Value::from_u64(32, (64 - n.leading_zeros()).max(1) as u64)
            }
            // VHDL `type'val(x)` / `type'pos(x)` — numeric identity (width is
            // applied by a Resize at the lower site).
            "$val" | "$pos" if !args.is_empty() => self.eval_expr(&args[0], locals),
            "unsigned" | "signed" => self.eval_expr(&args[0], locals),
            // std.standard `now` — current simulation time in fs.
            "$now" => Value::from_u64(64, self.time),
            // `$const_idx(val, i, w)`: element `i` (MSB-first) of a flat
            // constant array value with element width `w`.
            "$const_idx" if args.len() == 3 => self.eval_const_idx(args, locals),
            // Array size: `$array_size(arr)` (foreach) or `q.size()`.
            "$array_size" => {
                if let Some(Expr::Sig(sig)) = args.first() {
                    let sig = *sig as FlatSigId;
                    let n = self.mems.get(sig as usize).map_or(0, |m| m.len());
                    Value::from_u64(32, n as u64)
                } else {
                    Value::x(32)
                }
            }
            "to_hstring" | "to_ostring" | "to_bstring" | "to_string" if !args.is_empty() => {
                self.eval_to_string_family(name, args, shapes, locals)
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
            "$resolve_wand" | "$resolve_wor" | "$resolve_tri" => {
                let vals: Vec<Value> = args.iter().map(|a| self.eval_expr(a, locals)).collect();
                resolve_net(name, &vals)
            }
            // ieee.math_real transcendentals: `$mathreal::<op>(args)` —
            // the simulator's real-math builtins (see the lowerer's
            // `math_real_call` and `hdl_ir::math_real_call`).
            name if name.starts_with("$mathreal::") => {
                self.eval_math_real(&name["$mathreal::".len()..], args, locals)
            }
            _ => return None,
        })
    }

    /// `$mathreal::<op>(args)`: ieee.math_real transcendentals (bodiless
    /// in the embedded spec) — evaluated natively so expressions fold
    /// like a real simulator. Integer operands convert numerically; an
    /// unknown operand or an out-of-domain result reads X.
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
            // An element of a real-marked array blob is an f64 pattern
            // (array-of-real constants; the lowerer marks the blob).
            if v.real && w == 64 {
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
                    v.bits()
                        .iter()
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
        if name == "$this" {
            return Some(Value::from_u64(64, self.cur_obj.get()));
        }
        // Field write `obj.field = v` (expression form, works in functions too).
        if let Some(rest) = name.strip_prefix("$setf::") {
            return Some(self.eval_setf_field(rest, args, locals));
        }
        // `c.randomize()` — solve rand-field domains + constraints, write the
        // object's fields, return 1 on success / 0 on failure.
        if let Some(rest) = name.strip_prefix("$randomize::") {
            return Some(self.eval_randomize_fields(rest, args, locals));
        }
        if let Some(rest) = name.strip_prefix("$getf::") {
            return Some(self.eval_getf_field(rest, args, locals));
        }
        if let Some(rest) = name.strip_prefix("$method::") {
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

/// Resolve one bit of a Verilog resolved net from its driver values
/// (`$resolve_wand`/`$resolve_wor`/`$resolve_tri`). `vals` = driver values
/// followed by the pull/idle value as the last argument; z driver bits do
/// not participate, an x-ish driver bit yields x unless a stronger 0/1
/// dominates (wand: 0 wins, wor: 1 wins), and with no participating driver
/// the idle bit applies. `tri` yields x on driver conflict.
fn resolve_net(name: &str, vals: &[Value]) -> Value {
    let (drivers, idle) = match vals.split_last() {
        Some((d, rest)) => (rest, d.clone()),
        None => (&[][..], Value::from_bit(VZ)),
    };
    // The idle value is the last argument and carries the net's declared
    // width (the lowerer builds it so), so the result width matches the
    // target exactly — a Call result is not resized by the assign path.
    let w = idle.width().max(1);
    let idle = idle.resize(w);
    let drivers: Vec<Value> = drivers.iter().map(|d| d.resize(w)).collect();
    let mut bits = vec![VZ; w];
    for (i, bit) in bits.iter_mut().enumerate() {
        let ds: Vec<u8> = drivers
            .iter()
            .map(|d| d.bit(i))
            .filter(|b| *b != VZ)
            .collect();
        *bit = resolve_bit(name, &ds, idle.bit(i));
    }
    Value::from_bits(bits)
}

/// Resolve one net bit from the participating (non-z) driver bits and the
/// pull/idle bit: wand lets 0 dominate, wor lets 1, tri yields x on conflict.
fn resolve_bit(name: &str, ds: &[u8], idle_bit: u8) -> u8 {
    let xish = ds.iter().any(|b| is_xz(*b));
    match name {
        "$resolve_wand" => {
            if ds.contains(&V0) {
                V0
            } else if xish {
                VX
            } else if ds.contains(&V1) {
                V1
            } else {
                idle_bit
            }
        }
        "$resolve_wor" => {
            if ds.contains(&V1) {
                V1
            } else if xish {
                VX
            } else if ds.contains(&V0) {
                V0
            } else {
                idle_bit
            }
        }
        _ => {
            if ds.is_empty() {
                idle_bit
            } else if ds.iter().all(|b| *b == ds[0]) {
                ds[0]
            } else {
                VX
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_net;
    use hdl_ir::value::{Value, V0, V1, VX, VZ};

    /// resolve_net with driver bit-vectors plus the idle bit-vector (last arg).
    fn rn(name: &str, drivers: &[&[u8]], idle: &[u8]) -> Vec<u8> {
        let mut vals: Vec<Value> = drivers
            .iter()
            .map(|d| Value::from_bits(d.to_vec()))
            .collect();
        vals.push(Value::from_bits(idle.to_vec()));
        resolve_net(name, &vals).bits()
    }

    #[test]
    fn resolve_wand_table() {
        // wand: 0 dominates, then x, then 1, else the idle bit.
        assert_eq!(rn("$resolve_wand", &[&[V1], &[V0], &[VZ]], &[VZ]), vec![V0]);
        assert_eq!(rn("$resolve_wand", &[&[V1], &[VX], &[VZ]], &[VZ]), vec![VX]);
        assert_eq!(rn("$resolve_wand", &[&[V1], &[VZ]], &[VZ]), vec![V1]);
        assert_eq!(rn("$resolve_wand", &[&[VZ], &[VZ]], &[VZ]), vec![VZ]);
        // Pull/idle value applies only when no driver participates.
        assert_eq!(rn("$resolve_wand", &[&[VZ]], &[V1]), vec![V1]);
    }

    #[test]
    fn resolve_wor_table() {
        // wor: 1 dominates, then x, then 0, else the idle bit.
        assert_eq!(rn("$resolve_wor", &[&[V1], &[V0], &[VZ]], &[VZ]), vec![V1]);
        assert_eq!(rn("$resolve_wor", &[&[V0], &[VX], &[VZ]], &[VZ]), vec![VX]);
        assert_eq!(rn("$resolve_wor", &[&[V0], &[VZ]], &[VZ]), vec![V0]);
        assert_eq!(rn("$resolve_wor", &[&[VZ]], &[V0]), vec![V0]);
    }

    #[test]
    fn resolve_tri_conflict_and_idle() {
        // Conflict between two drivers -> x; agreement -> the value.
        assert_eq!(
            rn("$resolve_tri", &[&[V1, V0], &[V0, V1]], &[VZ, VZ]),
            vec![VX, VX]
        );
        assert_eq!(
            rn("$resolve_tri", &[&[V1, V0], &[V1, V0]], &[VZ, VZ]),
            vec![V1, V0]
        );
        // No participating driver -> idle (last arg), here pulled to 1.
        assert_eq!(rn("$resolve_tri", &[&[VZ, VZ]], &[V1, V1]), vec![V1, V1]);
        // Drivers resize to the idle (target) width: low bits are kept.
        assert_eq!(rn("$resolve_tri", &[&[V1, V0, V0, V0]], &[VZ]), vec![V1]);
    }
}
