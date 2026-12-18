//! Signed/unsigned binary operator evaluation, extracted from `eval.rs`:
//! the `eval_bin` dispatch (short-circuit, real-marked, signed) and the
//! sign-extended `eval_bin_signed` arithmetic path. Real-typed arithmetic
//! itself lives in `real_eval`.

use super::value_util::sign_extend;
use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{BinOp, Expr};

/// The short-circuit control forms' left-decides-right result (LRM 1076
/// §8.1, IEEE 1364 `&&`/`||`): `Some(result)` when the left operand alone
/// decides, `None` when the right operand must be evaluated (X/metavalues
/// are not decisive).
fn log_short_circuit(op: BinOp, lv: &Value) -> Option<Value> {
    let decisive = if op == BinOp::LogAnd {
        lv.to_u64() == Some(0)
    } else {
        lv.to_u64().is_some_and(|v| v != 0)
    };
    decisive.then(|| Value::from_u64(1, (op == BinOp::LogOr) as u64))
}

/// Result width of a signed binary op: shifts/rotates keep the left
/// operand's width, `*` widens to L+R+1 (the vendor std_logic_arith
/// convention — one past numeric_std's L+R; the extra sign-extension bit
/// matters when a mismatched-length assignment keeps the value's high
/// bits: the kept window sits one bit higher than under L+R), everything
/// else to the wider operand.
fn bin_result_width(op: BinOp, lw: usize, rw: usize) -> usize {
    if matches!(
        op,
        BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
    ) {
        lw.max(1)
    } else if op == BinOp::Mul {
        lw.saturating_add(rw).saturating_add(1).max(1)
    } else {
        lw.max(rw).max(1)
    }
}

impl Simulator {
    /// Binary operator: promote to real arithmetic when either side is
    /// real-typed, sign-extend when either side is VHDL signed, else the
    /// plain unsigned `Value::binop`.
    pub(super) fn eval_bin(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        locals: Option<&Vec<Value>>,
    ) -> Value {
        // LRM 1076 §8.1 short-circuit: the right operand is not evaluated
        // when the left decides the result (LogAnd/LogOr; X/metavalues and
        // a real-marked left are not decisive — those combine below).
        let lv = self.eval_tree(l, locals);
        if matches!(op, BinOp::LogAnd | BinOp::LogOr) {
            if let Some(r) = log_short_circuit(op, &lv) {
                return r;
            }
        }
        let rv = self.eval_tree(r, locals);
        // One flag lookup per operand yields both predicates (real, signed).
        let (lr, ls) = self.operand_flags(l, locals);
        let (rr, rs) = self.operand_flags(r, locals);
        // Real-typed: IEEE-754 on f64 operands. Scalar only — a real-marked
        // composite blob (all-real record/array, 64-bit words per field)
        // keeps the flat-span comparison: the f64 decode yields `None` and
        // the 0.0 fallback made every record `=` true (LRM 7.2). An INTEGER
        // side stays real: the widened `*` product is 65 bits and
        // `real(v * c)` converts its value, not its bits.
        let real_blob = |v: &Value| v.real && v.width() != 64;
        if (lv.real || rv.real || lr || rr) && !real_blob(&lv) && !real_blob(&rv) {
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

    /// Operand real/signed flags: `Sig` operands — the common `a + b`
    /// shape — take the inlined single-lookup path instead of a subtree
    /// walk; the value-level `real` markers cover function frames, whose
    /// slots have no type metadata the walk can see — test them first.
    fn operand_flags(&self, e: &Expr, locals: Option<&Vec<Value>>) -> (bool, bool) {
        match e {
            Expr::Sig(s) => self.sig_flags(*s, locals),
            _ => self.expr_flags(e, locals),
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
        // Shifts/rotates don't widen; `*` widens to the sum of operand widths
        // plus one (the vendor std_logic_arith convention, L+R+1 — one past
        // numeric_std's L+R). The extra sign-extension bit matters when a
        // mismatched-length assignment keeps the value's high bits: the kept
        // window sits one bit higher than under L+R.
        let w = bin_result_width(op, lv.width(), rv.width());
        let l2 = if ls { sign_extend(lv, w) } else { lv.resize(w) };
        let r2 = if rs { sign_extend(rv, w) } else { rv.resize(w) };
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
            return self.signed_cmp(op, &l2, &r2, w);
        }
        if matches!(op, BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Rem) {
            return self.signed_muldiv(op, &l2, &r2, w);
        }
        // Add/sub/equality on operands wider than 64 bits: the widened `*`
        // product is L+R+1 bits, so `b*q + r` chains run at 65. The
        // value-level binop reads u64 only — bit 64 was dropped, and the
        // zero-extension in `compare_eq` then reported equal 65-bit and
        // 32-bit values as unequal. i128 is exact at these widths.
        if matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Eq | BinOp::Ne | BinOp::EqStrict | BinOp::NeStrict
        ) && l2.is_known()
            && r2.is_known()
        {
            let to_i = |v: &Value| v.to_i128_signed(w);
            return match (to_i(&l2), to_i(&r2)) {
                (Some(a), Some(b)) => match op {
                    BinOp::Add => Value::from_i128(w, a.wrapping_add(b)),
                    BinOp::Sub => Value::from_i128(w, a.wrapping_sub(b)),
                    BinOp::Eq | BinOp::EqStrict => Value::from_u64(1, (a == b) as u64),
                    _ => Value::from_u64(1, (a != b) as u64),
                },
                _ => Value::x(w),
            };
        }
        l2.binop(op, &r2)
    }

    /// Mul/div/mod on the sign-extended operands, stored low `w` bits.
    /// i128 is exact at the widened-product widths; `rem` truncates toward
    /// zero, `mod` carries the divisor's sign (LRM 7.2.5). A div/mod by
    /// zero latches the math fault (LRM 7.2.1).
    fn signed_muldiv(&self, op: BinOp, l2: &Value, r2: &Value, w: usize) -> Value {
        let to_i = |v: &Value| v.to_i128_signed(w);
        if matches!(op, BinOp::Div | BinOp::Mod | BinOp::Rem) && to_i(r2) == Some(0) {
            self.math_fault.set(true);
        }
        match (to_i(l2), to_i(r2)) {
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
        }
    }
}
