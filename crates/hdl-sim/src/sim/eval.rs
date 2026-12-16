//! Expression evaluation: the `Expr` tree interpreter (`eval_expr`), the
//! static width inference used by call binding and assign widening
//! (`expr_width`), and the assign-target type conversion
//! (`convert_for_target`). Operator semantics live here — real-typed
//! arithmetic dispatches to `real_eval`, signed operands to the
//! sign-extended binop path below.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::image;
use super::value_util::{pack_str_value, sign_extend, truthy};
use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::verilog_lower::stream_reverse;
use hdl_ir::{BinOp, Expr, SigId, SigKind, UnOp};

impl Simulator {
    /// Convert an assigned value to the target signal's type: integer -> real
    /// (value becomes f64), real -> integer (round to nearest, per Verilog).
    pub(super) fn convert_for_target(
        &self,
        lhs: &Expr,
        rhs: &Expr,
        v: Value,
        locals: Option<&Vec<Value>>,
    ) -> Value {
        if let Expr::Sig(s) = lhs {
            let i = *s as usize;
            if i < self.flat.signals.len() {
                let sig = &self.flat.signals[i];
                let target_real = sig.kind == SigKind::Real;
                // A scalar real target is exactly 64 bits. An array-of-real
                // signal (width > 64, same SigKind::Real so indexed element
                // reads decode f64) carries a bit blob, not one number: a
                // whole-array copy must pass through unscaled, or the int→
                // real arm truncates it to the low word's integer value
                // re-wrapped as an f64 (`arr := F()` losing all but the
                // last element).
                let scalar_real = sig.width.max(1) == 64;
                // A real-marked value (mem word of a real array, function
                // slot holding f64 bits) stays real even though the expr
                // carries no type metadata. Leaf RHS shapes answer without
                // a subtree walk.
                let src_real = match rhs {
                    Expr::Real(_) => true,
                    Expr::Lit(_) => false,
                    Expr::Sig(s) => self.sig_flags(*s, locals).0,
                    _ => self.expr_real(rhs, locals),
                } || v.real;
                if target_real && scalar_real && !src_real {
                    // Integer -> real signal assignment: two's-complement
                    // bits decode as signed at the source width (see
                    // `operand_f64` — zero-extension turned `r <= -2`
                    // into 4294967294.0).
                    return match v.to_u64() {
                        Some(n) => {
                            let w = v.width();
                            let f = if w < 64 {
                                if (n >> (w - 1)) & 1 == 1 {
                                    ((n | (u64::MAX << w)) as i64) as f64
                                } else {
                                    n as f64
                                }
                            } else if w == 64 {
                                // A 64-bit integer converts as signed, not as
                                // its unsigned bit pattern (2**64 + value).
                                (n as i64) as f64
                            } else {
                                n as f64
                            };
                            Value::from_f64(f)
                        }
                        // A real signal never holds a metavalue: unknown
                        // integer bits convert to the numeric 0.0.
                        None => Value::from_f64(0.0),
                    };
                }
                if !target_real && src_real && v.width() == 64 && sig.real_ranges.is_empty() {
                    // Only a 64-bit value is a scalar real: a real-marked
                    // wider blob (record/array of reals via `Value::concat`)
                    // is a bit field copy, not one number — converting it
                    // would `to_f64`-fail to all-X. A target with registered
                    // real-field ranges (a record whose fields are real) is
                    // bit-width-identical to a 64-bit real but receives the
                    // raw blob too (`rec_sig <= mk(77.0)` storing 77.0, not
                    // its integer round) — the int coercion here exists for
                    // scalar integer targets only.
                    let w = sig.width.max(1);
                    return match v.to_f64() {
                        Some(f) => Value::from_u64(w, (f.round() as i64) as u64),
                        None => Value::x(w),
                    };
                }
            }
        }
        v
    }

    /// Evaluate an expression tree to a value. `locals` is the subprogram
    /// frame: `Expr::Sig` ids below `locals.len()` are frame slots, not
    /// signals (matching `store_value` on the write side).
    ///
    /// Stable trees (flat/arena-owned — everything except the per-call
    /// clones, see `stable_trees`) are compiled once to bytecode
    /// (`sim/bytecode.rs`) and run as a flat op loop; anything else takes
    /// the tree walk below.
    pub(super) fn eval_expr(&self, e: &Expr, locals: Option<&Vec<Value>>) -> Value {
        // When no explicit locals are given but the current process has an
        // active procedure call on its frame stack, use that procedure's
        // locals (wait-in-procedure support: procedure body statements execute
        // through the normal frame path, which passes None).
        let effective = match locals {
            Some(l) => Some(l),
            None => self.cur_proc.and_then(|pid| {
                self.proc_rt
                    .get(pid as usize)
                    .and_then(|rt| rt.locals_stack.last())
            }),
        };
        if self.stable_trees.get() {
            let tag = effective.map_or(0, |l| l.len() as u32 + 1);
            if let Some(code) = self.expr_code_for(e, tag) {
                return self.run_code(&code, effective);
            }
        }
        self.eval_tree(e, effective)
    }

    /// The tree-walking evaluator (the bytecode fallback, and the only path
    /// in unstable-tree contexts). Recursive calls inside this module go
    /// here directly — the compile cache is probed once per top-level
    /// `eval_expr`, not per node.
    pub(super) fn eval_tree(&self, e: &Expr, locals: Option<&Vec<Value>>) -> Value {
        match e {
            Expr::Lit(v) => v.clone(),
            Expr::Real(x) => Value::from_f64(*x),
            Expr::SigAttr { sig, attr } => self.eval_sig_attr(*sig, attr, locals),
            Expr::Sig(s) => self.eval_sig_read(*s, locals),
            Expr::Hier(_) => Value::x(1), // resolved at elaboration
            Expr::Bin { op, l, r } => self.eval_bin(*op, l, r, locals),
            Expr::Rising(e) => self.eval_edge(e, locals, true),
            Expr::Falling(e) => self.eval_edge(e, locals, false),
            Expr::Prev(e) => self.eval_prev(e, locals),
            Expr::ToInt(e) => self.eval_to_int(e, locals),
            Expr::ToString {
                e,
                boolean,
                enum_lits,
            } => self.eval_to_string(e, *boolean, enum_lits, locals),
            Expr::Un { op, e } => self.eval_un(*op, e, locals),
            Expr::Cond { c, t, e } => {
                let cv = self.eval_tree(c, locals);
                if truthy(&cv) {
                    self.eval_tree(t, locals)
                } else {
                    self.eval_tree(e, locals)
                }
            }
            Expr::Concat(parts) => {
                let vals: Vec<Value> = parts.iter().map(|p| self.eval_tree(p, locals)).collect();
                Value::concat(&vals)
            }
            // SV streaming operator `{<<W{e}}` (LRM 11.4.14).
            Expr::Stream { e, slice } => {
                let v = self.eval_tree(e, locals);
                stream_reverse(&v, *slice)
            }
            Expr::Replicate { count, e } => {
                let n = self.eval_tree(count, locals).to_u64().unwrap_or(0) as usize;
                let v = self.eval_tree(e, locals);
                Value::concat(&vec![v; n])
            }
            Expr::Resize { e, width, signed } => self.eval_resize(e, *width, *signed, locals),
            Expr::Signed(e) => self.eval_tree(e, locals),
            Expr::Sel { e, msb, lsb } => self.eval_sel(e, msb, lsb, locals),
            Expr::Idx { e, i } => self.eval_idx(e, i, locals),
            Expr::Call { name, args, shapes } => self.eval_call(e, name, args, shapes, locals),
        }
    }

    /// `resize(x, n)` — zero/sign-extend or truncate to `width`.
    fn eval_resize(
        &self,
        e: &Expr,
        width: usize,
        signed: bool,
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let v = self.eval_tree(e, locals);
        if signed && v.width() < width {
            sign_extend(&v, width)
        } else {
            v.resize(width)
        }
    }

    /// Bit-select `e[msb:lsb]` with runtime bounds.
    fn eval_sel(&self, e: &Expr, msb: &Expr, lsb: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_tree(e, locals);
        let m = self.eval_tree(msb, locals).to_u64().unwrap_or(0) as usize;
        let l = self.eval_tree(lsb, locals).to_u64().unwrap_or(0) as usize;
        let mut out = v.slice(m, l);
        // A real-typed record field keeps its IEEE-754 marker at the value
        // level: `Value::slice` clears it, and an unmarked f64 bit pattern
        // flowing into a function frame (or any typed consumer) reads as
        // its raw integer pattern instead of the real value.
        if self.sel_real_len(e, msb, lsb, locals.map(|lv| lv.len())) {
            out.real = true;
        }
        // Value-level rule for slices the type side cannot fold: an
        // array-of-real element read lowers with direction-conditional
        // bounds (`Cond` over the ascending flag), so `sel_real_len` bails
        // — a whole f64 word sliced from a real-marked blob is an f64.
        if v.real && out.width() == 64 {
            out.real = true;
        }
        out
    }

    /// `sig'length` / `sig'high` / `sig'low` — attribute reads on signals
    /// and function formals.
    pub(super) fn eval_sig_attr(
        &self,
        sig: SigId,
        attr: &str,
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let sig = sig as usize;
        // Function-local slots share the id space with flat signals
        // (Expr::Sig resolves locals first); a formal's `sig'length`
        // must come from the bound value, not an unrelated flat
        // signal.
        if let Some(l) = locals {
            if sig < l.len() {
                return self.eval_local_attr(sig, attr, l);
            }
        }
        // Element count: live word count once words exist, declared depth
        // before the first write, or flat bit width for plain vectors.
        let n = if self.is_mem[sig] {
            match self.mems.get(sig) {
                Some(m) if !m.is_empty() => m.len().max(1),
                _ => self.flat.signals[sig].mem.unwrap_or(0).max(1),
            }
        } else {
            self.flat.signals[sig].width.max(1)
        };
        let v = match attr {
            "length" => n as u64,
            "high" | "left" => (n as u64).saturating_sub(1),
            _ => 0, // low | right
        };
        Value::from_u64(32, v)
    }

    /// Attribute of a function-local slot (a formal): an unconstrained
    /// formal adopts the actual's bounds and direction from the shape slots.
    fn eval_local_attr(&self, sig: usize, attr: &str, l: &[Value]) -> Value {
        let w = l[sig].width();
        let rd = |id: u32| l.get(id as usize).and_then(|v| v.to_u64()).unwrap_or(0);
        let (lo, asc) = self
            .cur_fn
            .get()
            .and_then(|fi| {
                let formal = sig.checked_sub(1)?;
                self.flat.functions[fi]
                    .hidden
                    .iter()
                    .find(|h| h.formal == formal)
                    .map(|h| (rd(h.lo), rd(h.asc) != 0))
            })
            .unwrap_or((0, false));
        let hi = lo + w as u64 - 1;
        let v = match attr {
            "length" => w as u64,
            "high" => hi,
            "low" => lo,
            "left" if asc => lo,
            "left" => hi,
            "right" if asc => hi,
            "right" => lo,
            _ => 0,
        };
        Value::from_u64(32, v)
    }

    /// A plain signal (or frame slot) read; memory-backed signals read as
    /// their whole concatenated value (see `mem_flat`).
    pub(super) fn eval_sig_read(&self, s: SigId, locals: Option<&Vec<Value>>) -> Value {
        let i = s as usize;
        if let Some(l) = locals {
            if i < l.len() {
                return l[i].clone();
            }
        }
        if i < self.vals.len() {
            // Memory-backed signal read as a whole: concatenate the
            // words (element 0 = MSB) — element writes bypass `vals`,
            // so the words are the value's home.
            if self.is_mem[i] {
                return self.mem_flat(i);
            }
            self.vals[i].clone()
        } else {
            Value::x(1)
        }
    }

    /// Binary operator: promote to real arithmetic when either side is
    /// real-typed, sign-extend when either side is VHDL signed, else the
    /// plain unsigned `Value::binop`.
    fn eval_bin(&self, op: BinOp, l: &Expr, r: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let lv = self.eval_tree(l, locals);
        let rv = self.eval_tree(r, locals);
        // One flag lookup per operand yields both predicates (real, signed).
        // `Sig` operands — the common `a + b` shape — take the inlined
        // single-lookup path instead of a subtree walk; the value-level
        // `real` markers cover function frames, whose slots have no type
        // metadata the walk can see — test them first.
        let (lr, ls) = match l {
            Expr::Sig(s) => self.sig_flags(*s, locals),
            _ => self.expr_flags(l, locals),
        };
        let (rr, rs) = match r {
            Expr::Sig(s) => self.sig_flags(*s, locals),
            _ => self.expr_flags(r, locals),
        };
        // Real-typed expression: IEEE-754 arithmetic on f64 operands.
        // Scalar only: a real-marked composite (an all-real record or
        // array blob, 64-bit f64 words per field/element) must keep the
        // flat-span comparison — decoding it as one f64 yields `None`
        // (width ≠ 64) and the 0.0 fallback made every record `=`
        // comparison true (LRM 7.2: record equality compares every
        // element).
        if (lv.real || rv.real || lr || rr) && lv.width() <= 64 && rv.width() <= 64 {
            return self.eval_bin_real(op, l, r, &lv, &rv, locals);
        }
        // VHDL signed operands: extend each side to the wider width per its
        // own signedness before arithmetic/comparison (zero-extend is the
        // default).
        if ls || rs {
            return self.eval_bin_signed(op, &lv, &rv, ls, rs);
        }
        if matches!(op, BinOp::Div | BinOp::Mod | BinOp::Rem)
            && rv.to_u64().map(|v| v == 0).unwrap_or(false)
        {
            self.math_fault.set(true);
        }
        lv.binop(op, &rv)
    }

    /// The signed-operand path of `eval_bin`: extend each side to the
    /// common width per its own signedness (signed sides sign-extend,
    /// unsigned sides zero-extend), then compare as i128 or run
    /// two's-complement arithmetic. A mixed signed×unsigned multiply must
    /// zero-extend the unsigned side — sign-extending it (the old
    /// both-sides rule) turned a one-hot factor with its MSB set into a
    /// negative operand (the mirrored barrel's shift-by-0 negation).
    /// Latch a math fault on integer div/mod/rem by zero (LRM 7.2.1).
    fn check_div_zero(&self, op: BinOp, rv: &Value, w: usize) {
        if matches!(op, BinOp::Div | BinOp::Mod | BinOp::Rem) && rv.to_i128_signed(w) == Some(0) {
            self.math_fault.set(true);
        }
    }

    fn signed_cmp(&self, op: BinOp, l2: &Value, r2: &Value, w: usize) -> Value {
        let to_i = |v: &Value| v.to_i128_signed(w);
        match (to_i(l2), to_i(r2)) {
            (Some(a), Some(b)) => Value::from_u64(
                1,
                match op {
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    _ => a >= b,
                } as u64,
            ),
            _ => Value::x(1),
        }
    }

    pub(super) fn eval_bin_signed(
        &self,
        op: BinOp,
        lv: &Value,
        rv: &Value,
        ls: bool,
        rs: bool,
    ) -> Value {
        // Shifts/rotates don't widen; `*` widens to the sum of operand widths.
        let w = if matches!(
            op,
            BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
        ) {
            lv.width().max(1)
        } else if op == BinOp::Mul {
            lv.width().saturating_add(rv.width()).max(1)
        } else {
            lv.width().max(rv.width()).max(1)
        };
        let l2 = if ls { sign_extend(lv, w) } else { lv.resize(w) };
        let r2 = if rs { sign_extend(rv, w) } else { rv.resize(w) };
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
            return self.signed_cmp(op, &l2, &r2, w);
        }
        // Mul/div/mod: compute as i128 on the sign-extended operands, store
        // low w bits. `rem` truncates toward zero, `mod` carries the divisor's
        // sign (LRM 7.2.5).
        if matches!(op, BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Rem) {
            let to_i = |v: &Value| v.to_i128_signed(w);
            self.check_div_zero(op, &r2, w);
            return match (to_i(&l2), to_i(&r2)) {
                (Some(a), Some(b)) if b != 0 || op == BinOp::Mul => {
                    let r = match op {
                        BinOp::Mul => a.wrapping_mul(b),
                        BinOp::Div => a / b,
                        BinOp::Rem => a % b,
                        _ => {
                            let r = a % b;
                            if r != 0 && ((r < 0) != (b < 0)) {
                                r + b
                            } else {
                                r
                            }
                        }
                    };
                    Value::from_i128(w, r)
                }
                _ => Value::x(w),
            };
        }
        l2.binop(op, &r2)
    }

    /// `to_integer(e)` (`Expr::ToInt`): a 32-bit two's complement result,
    /// rounding real operands to nearest.
    fn eval_to_int(&self, e: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_tree(e, locals);
        // One walk for both flags; the value marker covers real
        // formals/locals in function frames.
        let (er, es) = self.expr_flags(e, locals);
        // Real operand (`integer(r)`, `to_integer(r)`): round to the
        // nearest integer, ties away from zero (VHDL LRM).
        if er || v.real {
            return match v.to_f64() {
                Some(f) => Value::from_u64(32, (f.round() as i64) as u64),
                None => Value::x(32),
            };
        }
        match v.to_u64() {
            Some(n) => {
                // Signed operand (e.g. `to_integer(signed_val)`): decode
                // as a signed value, keep the 32-bit two's complement.
                if es {
                    let w = v.width();
                    let x = if w < 64 && (n >> (w - 1)) & 1 == 1 {
                        (n | (u64::MAX << w)) as i64
                    } else {
                        n as i64
                    };
                    Value::from_u64(32, x as u64)
                } else {
                    Value::from_u64(32, n)
                }
            }
            None => Value::x(32),
        }
    }

    /// `to_string(e)` (`Expr::ToString`): the image rendering packed as a
    /// string value.
    fn eval_to_string(
        &self,
        e: &Expr,
        boolean: bool,
        enum_lits: &[String],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let v = self.eval_tree(e, locals);
        // A real-typed value from a function frame (or `real'image`) has no
        // static type metadata for `expr_real` to find — the value's own
        // marker is what says its bits are an IEEE-754 pattern, so the
        // renderer must honor it too or print the raw bit integer.
        let (er, es) = self.expr_flags(e, locals);
        let s = image::format_image(&v, er || v.real, es, boolean, enum_lits);
        pack_str_value(&s)
    }

    /// Unary operators; real operands go through f64 negation/abs.
    fn eval_un(&self, op: UnOp, e: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_tree(e, locals);
        if self.expr_real(e, locals) || v.real {
            return self.eval_un_real(op, &v);
        }
        v.unop(op)
    }

    /// Element read `e[i]`: memory words come from `mems`, plain vectors
    /// bit-select the whole value.
    fn eval_idx(&self, e: &Expr, i: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let addr = self.eval_tree(i, locals);
        let Some(a) = addr.to_u64() else {
            return Value::x(1);
        };
        match e {
            // Frame slots shadow flat signals (matching `eval_sig_read`): a
            // slot id below the frame length is never a memory read, or a
            // frame slot colliding with a memory-backed flat signal id
            // reads the wrong (whole, foreign-width) word.
            Expr::Sig(s)
                if (*s as usize) >= locals.map_or(0, |l| l.len())
                    && (*s as usize) < self.is_mem.len()
                    && self.is_mem[*s as usize] =>
            {
                let sig = *s as usize;
                let r = self.mems[sig]
                    .get(a as usize)
                    .cloned()
                    .unwrap_or_else(|| Value::x(self.flat.signals[sig].width.max(1)));
                r
            }
            _ => {
                let v = self.eval_tree(e, locals);
                Value::from_bit(v.bit(a as usize))
            }
        }
    }

    /// Static width of an expression: the width a lowered context (assign,
    /// call argument binding) assumes for it. Frame slots resolve first,
    /// like `eval_expr`.
    pub(super) fn expr_width(&self, e: &Expr, locals: Option<&Vec<Value>>) -> usize {
        match e {
            Expr::Lit(v) => v.width(),
            Expr::Real(_) => 64,
            Expr::SigAttr { .. } | Expr::Hier(_) => 32,
            Expr::Sig(s) => {
                if let Some(l) = locals {
                    if (*s as usize) < l.len() {
                        return l[*s as usize].width();
                    }
                }
                self.flat.signals[*s as usize].width.max(1)
            }
            Expr::Bin { l, r, .. } => self.expr_width(l, locals).max(self.expr_width(r, locals)),
            Expr::Un { e, .. } => self.expr_width(e, locals),
            Expr::Cond { t, e, .. } => self.expr_width(t, locals).max(self.expr_width(e, locals)),
            Expr::Concat(parts) => parts.iter().map(|p| self.expr_width(p, locals)).sum(),
            // The streamed value has the operand's width (chunks re-ordered,
            // none added or removed).
            Expr::Stream { e, .. } => self.expr_width(e, locals),
            Expr::Sel { msb, lsb, .. } => {
                let a = self.eval_tree(msb, locals).to_u64().unwrap_or(1) as usize;
                let b = self.eval_tree(lsb, locals).to_u64().unwrap_or(0) as usize;
                a.abs_diff(b) + 1
            }
            // An index over a mem-backed signal reads one word (the row
            // width), like `func_arg_width`'s arm — a one-wide answer
            // mis-splits a concatenation target of such indexes (`m(2) <=
            // agg` lowering to a Concat of two words) and mis-sizes
            // composite context widths. Plain vectors keep the bit-read
            // assumption.
            Expr::Idx { e, .. } => match e.as_ref() {
                Expr::Sig(s)
                    if locals.is_none_or(|l| (*s as usize) >= l.len())
                        && (*s as usize) < self.is_mem.len()
                        && self.is_mem[*s as usize] =>
                {
                    self.flat.signals[*s as usize].width.max(1)
                }
                _ => 1,
            },
            Expr::Call { name, args, .. } => {
                // `$const_idx(val, idx, w)` — element `w` of a flat constant
                // array: the element width is the third argument (a literal
                // at every lowering site). Without it the call's width reads
                // the 1-wide fallback, and an unconstrained-array overload
                // (a width-1 formal) then absorbs a call an exact-width
                // overload should take — `to_string(integer_expr)` bound the
                // `std_ulogic_vector` overload and rendered bit characters.
                if name == "$const_idx" {
                    if let Some(w) = args.get(2) {
                        return self.eval_tree(w, locals).to_u64().unwrap_or(1).max(1) as usize;
                    }
                }
                self.func_match(name, args, locals)
                    .map(|i| self.flat.functions[i].ret_width)
                    .unwrap_or(1)
            }
            Expr::Replicate { e, .. } => self.expr_width(e, locals),
            Expr::Rising(_) | Expr::Falling(_) => 1,
            Expr::Prev(e) => self.expr_width(e, locals),
            Expr::ToInt(_) => 32,
            Expr::ToString { .. } => 8 * 12, // decimal digits, upper bound
            Expr::Resize { width, .. } => *width,
            Expr::Signed(e) => self.expr_width(e, locals),
        }
    }
}
