//! IEEE-754 evaluation for real-typed expressions: operand decoding,
//! arithmetic/comparison, and constant select bounds.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/probe.rs`.

use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{BinOp, Expr, UnOp};

/// GHDL-compatible flush-to-zero for subnormal results: values in
/// (0, 2^-1023) flush to zero. 2^-1023 itself stays > 0.
fn ftz(r: f64) -> f64 {
    if r != 0.0 && r.abs() < 2.0_f64.powi(-1023) {
        0.0_f64.copysign(r)
    } else {
        r
    }
}

impl Simulator {
    /// Unary op on a real-typed operand (`-r`, `+r`, `abs(r)`): IEEE-754
    /// negate/abs on the f64. A REAL never carries a metavalue, so unknown
    /// bits yield the implementation-defined numeric 0.0, not an X result.
    pub(super) fn eval_un_real(&self, op: UnOp, v: &Value) -> Value {
        let x = v.to_f64().unwrap_or(0.0);
        match op {
            UnOp::Neg => Value::from_f64(-x),
            UnOp::Pos => Value::from_f64(x),
            UnOp::Abs => Value::from_f64(x.abs()),
            _ => Value::x(64),
        }
    }
}

impl Simulator {
    /// One operand of a real-typed binop as f64: real operands decode their
    /// bit pattern, integer operands convert their integer value.
    fn operand_f64(&self, e: &Expr, v: &Value, locals: Option<&Vec<Value>>) -> Option<f64> {
        self.operand_f64_flagged(v, self.expr_real(e, locals))
    }

    /// [`Self::operand_f64`] with the operand's real flag supplied (the
    /// bytecode path bakes it at compile time, so no expr walk is needed).
    ///
    /// A REAL never carries a metavalue (IEEE 1076 scalar type semantics):
    /// an operand whose bits are unknown still yields a numeric result —
    /// the implementation-defined 0.0 (matching the reference simulator) —
    /// so the produced REAL is always a known f64, never an X value.
    pub(super) fn operand_f64_flagged(&self, v: &Value, real: bool) -> Option<f64> {
        let f = if real || v.real {
            v.to_f64()
        } else {
            // Integer operand in a real context: a value conversion
            // (`real(x)` lowers to `x * 1.0`), so two's-complement bits
            // decode as SIGNED at the operand's own width. Zero-extension
            // made `real(-2)` evaluate to 4294967294.0 — every negative
            // integer through `floor`/`ceil`/`round` cascaded garbage into
            // constant initializers. Variables and literals carry no type
            // metadata (frame slots are untyped), so the value's own width
            // is the only available sign boundary. Operands wider than 64
            // bits are widened `*` products (L+R+1, see `eval_bin_signed`);
            // the low 64 bits of a 65-bit two's complement equal the
            // 64-bit two's complement whenever the value fits in i63, so
            // they decode SIGNED too.
            v.to_u64().map(|n| {
                let w = v.width();
                if w < 64 {
                    if (n >> (w - 1)) & 1 == 1 {
                        ((n | (u64::MAX << w)) as i64) as f64
                    } else {
                        n as f64
                    }
                } else {
                    // A 64-bit-or-wider integer operand converts as
                    // SIGNED: the widened product `v * c` is 64/65 bits
                    // wide, and reading its bits unsigned turned every
                    // negative value into 2**64 + value.
                    (n as i64) as f64
                }
            })
        };
        Some(f.unwrap_or(0.0))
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
        self.real_binop(op, a, b)
    }

    /// Value-level real binop for compiled ops: operand real flags baked.
    pub(super) fn eval_bin_real_v(
        &self,
        op: BinOp,
        l_real: bool,
        r_real: bool,
        lv: &Value,
        rv: &Value,
    ) -> Value {
        let a = self.operand_f64_flagged(lv, l_real);
        let b = self.operand_f64_flagged(rv, r_real);
        self.real_binop(op, a, b)
    }

    /// The op dispatch shared by both real paths.
    fn real_binop(&self, op: BinOp, a: Option<f64>, b: Option<f64>) -> Value {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Rem => {
                match (a, b) {
                    (Some(x), Some(y)) => Value::from_f64(ftz(match op {
                        BinOp::Add => x + y,
                        BinOp::Sub => x - y,
                        BinOp::Mul => x * y,
                        BinOp::Div => x / y,
                        _ => x % y,
                    })),
                    _ => Value::x(64),
                }
            }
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
                // Subnormal results are flushed to zero (GHDL-compatible
                // FTZ: 2.0**(-1024) = 0.0, not 5.6e-309).
                (Some(x), Some(y)) => Value::from_f64(ftz(x.powf(y))),
                _ => Value::x(64),
            },
            _ => Value::x(64), // bitwise/shift ops on reals: undefined
        }
    }
}
