//! VHDL-2008 std.standard MINIMUM/MAXIMUM (predefined for scalar types):
//! the system-call arm and its native evaluation. Child module of `sim`
//! so it can read the kernel's private fields, the same pattern as
//! `sim/ckpt.rs`.

use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{Expr, ShapeBind};

impl Simulator {
    /// Whether `bare` — the call designator with the unit qualifier already
    /// split off — is the MINIMUM/MAXIMUM builtin (VHDL-2008 std.standard
    /// predefined, or std_logic_arith's MIN/MAX extension), including the
    /// lowerer's return-type suffix (`minimum#real`) on a resolved call
    /// site.
    pub(super) fn is_min_max_name(bare: &str) -> bool {
        let base = bare.split('#').next().unwrap_or(bare);
        matches!(base, "minimum" | "maximum" | "min" | "max")
    }

    /// The `minimum`/`maximum`/`min`/`max` system arm: a two-argument call.
    /// A bodied user overload shadows the builtin (numeric_std's vector
    /// MINIMUM/MAXIMUM or a design's own MIN; LRM 1076 §11.3 hides only the
    /// implicit declaration with the same signature).
    pub(super) fn eval_min_max_call(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        if let Some(fi) = self.func_match_strict(name, args, locals) {
            return self.run_func(fi, args, shapes, locals);
        }
        let bare = name.rsplit('\u{1f}').next().unwrap_or(name);
        let base = bare.split('#').next().unwrap_or(bare);
        let want_max = base == "maximum" || base == "max";
        self.eval_min_max(want_max, args, locals)
    }

    /// Native `minimum`/`maximum`: evaluate both operands and return the
    /// winning operand's own Value — its width and marks. The comparison
    /// kind follows the operands' types (the same flag lookup as
    /// `eval_bin`): real compares numerically (f64), integer/time compare
    /// as signed two's complement at the value's own width (a 32-bit
    /// negative integer is not a huge unsigned pattern), booleans and
    /// enumerations compare as unsigned positions (a 1-bit `true` is
    /// position 1, not -1). An unknown integer/enum operand reads X of the
    /// left operand's width.
    fn eval_min_max(&self, want_max: bool, args: &[Expr], locals: Option<&Vec<Value>>) -> Value {
        let lv = self.eval_expr(&args[0], locals);
        let rv = self.eval_expr(&args[1], locals);
        let (lreal, lsigned) = match &args[0] {
            Expr::Sig(s) => self.sig_flags(*s, locals),
            _ => self.expr_flags(&args[0], locals),
        };
        let (rreal, rsigned) = match &args[1] {
            Expr::Sig(s) => self.sig_flags(*s, locals),
            _ => self.expr_flags(&args[1], locals),
        };
        if lreal || rreal || lv.real || rv.real {
            return self.min_max_real(want_max, &lv, &rv, lreal || lv.real, rreal || rv.real);
        }
        if lsigned || rsigned {
            self.min_max_signed(want_max, &lv, &rv)
        } else {
            self.min_max_positional(want_max, &lv, &rv)
        }
    }

    /// The real path: numeric f64 comparison; the winner's Value carries
    /// the answer.
    fn min_max_real(
        &self,
        want_max: bool,
        lv: &Value,
        rv: &Value,
        lreal: bool,
        rreal: bool,
    ) -> Value {
        let lf = self.operand_f64_flagged(lv, lreal);
        let rf = self.operand_f64_flagged(rv, rreal);
        match (lf, rf) {
            (Some(a), Some(b)) => {
                let take_l = if want_max { a >= b } else { a <= b };
                if take_l {
                    lv.clone()
                } else {
                    rv.clone()
                }
            }
            _ => Value::x(64),
        }
    }

    /// The integer/time path: two's-complement comparison at each value's
    /// own width.
    fn min_max_signed(&self, want_max: bool, lv: &Value, rv: &Value) -> Value {
        let signed_of = |v: &Value| {
            v.to_u64().map(|n| {
                let w = v.width();
                if w < 64 && (n >> (w - 1)) & 1 == 1 {
                    (n | (u64::MAX << w)) as i64
                } else {
                    n as i64
                }
            })
        };
        match (signed_of(lv), signed_of(rv)) {
            (Some(a), Some(b)) => {
                let take_l = if want_max { a >= b } else { a <= b };
                if take_l {
                    lv.clone()
                } else {
                    rv.clone()
                }
            }
            _ => Value::x(lv.width()),
        }
    }

    /// The enumeration/boolean path: non-negative positions, unsigned.
    fn min_max_positional(&self, want_max: bool, lv: &Value, rv: &Value) -> Value {
        match (lv.to_u64(), rv.to_u64()) {
            (Some(a), Some(b)) => {
                let take_l = if want_max { a >= b } else { a <= b };
                if take_l {
                    lv.clone()
                } else {
                    rv.clone()
                }
            }
            _ => Value::x(lv.width()),
        }
    }
}
