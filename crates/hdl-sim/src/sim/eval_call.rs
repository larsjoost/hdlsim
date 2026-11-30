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
use hdl_ir::value::{Value, V0, V1, VDASH, VU, VZ};
use hdl_ir::{Expr, ShapeBind};

impl Simulator {
    /// Evaluate a call expression: system functions first, then SV class
    /// constructs, then user functions. An unknown name reads X.
    pub(super) fn eval_call(
        &self,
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
        if let Some(fi) = self.func_match(name, args, locals) {
            return self.run_func(fi, args, shapes, locals);
        }
        Value::x(32)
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
            _ => return None,
        })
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
