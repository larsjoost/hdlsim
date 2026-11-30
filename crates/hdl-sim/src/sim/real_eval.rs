//! IEEE-754 evaluation for real-typed expressions: operand decoding,
//! arithmetic/comparison, and constant select bounds.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/probe.rs`.

use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{BinOp, Expr};

impl Simulator {
    /// One operand of a real-typed binop as f64: real operands decode their
    /// bit pattern, integer operands convert their integer value.
    fn operand_f64(&self, e: &Expr, v: &Value, locals: Option<&Vec<Value>>) -> Option<f64> {
        if self.expr_real(e, locals) || v.real {
            v.to_f64()
        } else {
            // Integer operand in a real context: a value conversion
            // (`real(x)` lowers to `x * 1.0`), so two's-complement bits
            // decode as SIGNED at the operand's own width. Zero-extension
            // made `real(-2)` evaluate to 4294967294.0 — every negative
            // integer through `floor`/`ceil`/`round` cascaded garbage into
            // constant initializers. Variables and literals carry no type
            // metadata (frame slots are untyped), so the value's own width
            // is the only available sign boundary; operands wider than
            // 64 bits are physical/time values, which are non-negative.
            v.to_u64().map(|n| {
                let w = v.width();
                if w < 64 && (n >> (w - 1)) & 1 == 1 {
                    ((n | (u64::MAX << w)) as i64) as f64
                } else {
                    n as f64
                }
            })
        }
    }

    /// IEEE-754 arithmetic/comparison for real-typed binops.
    pub(super) fn eval_bin_real(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        lv: &Value,
        rv: &Value,
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let a = self.operand_f64(l, lv, locals);
        let b = self.operand_f64(r, rv, locals);
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => match (a, b) {
                (Some(x), Some(y)) => Value::from_f64(match op {
                    BinOp::Add => x + y,
                    BinOp::Sub => x - y,
                    BinOp::Mul => x * y,
                    BinOp::Div => x / y,
                    _ => x % y,
                }),
                _ => Value::x(64),
            },
            BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict => match (a, b) {
                (Some(x), Some(y)) => Value::from_u64(
                    1,
                    match op {
                        BinOp::Lt => x < y,
                        BinOp::Le => x <= y,
                        BinOp::Gt => x > y,
                        BinOp::Ge => x >= y,
                        // Reals carry no metavalues: the strict variants
                        // (VHDL `=`/`/=` lowering) compare identically.
                        BinOp::Eq | BinOp::EqStrict => x == y,
                        _ => x != y,
                    } as u64,
                ),
                _ => Value::x(1),
            },
            BinOp::Pow => match (a, b) {
                // VHDL `**` with a real operand is real exponentiation
                // (LRM 1076 §4.1: integer or real exponent on a real
                // base). A negative base with a fractional exponent is
                // NaN — the X-free f64 carries it as a real NaN.
                (Some(x), Some(y)) => Value::from_f64(x.powf(y)),
                _ => Value::x(64),
            },
            _ => Value::x(64), // bitwise/shift ops on reals: undefined
        }
    }
}
