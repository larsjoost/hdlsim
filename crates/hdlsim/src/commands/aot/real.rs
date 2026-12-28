//! Real-typed expression classification and f64 code generation.
//!
//! Real signals store their IEEE-754 f64 bit pattern in the same `u64`
//! slot as integer signals (`SigKind::Real`). At codegen time we
//! classify each expression as real-typed or integer-typed (mirroring
//! the interpreter's `expr_real`) and emit `f64::from_bits` / `.to_bits()`
//! conversions at the boundaries. Real arithmetic uses native f64
//! operations with GHDL-compatible flush-to-zero (FTZ) for subnormal
//! results.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, SigKind};

/// Whether a signal is real-typed.
pub(super) fn sig_is_real(flat: &Flat, sid: hdl_ir::SigId) -> bool {
    flat.signals
        .get(sid as usize)
        .is_some_and(|s| s.kind == SigKind::Real)
}

/// Whether an expression is real-typed. Mirrors the interpreter's
/// `expr_real` (sim/type_flags.rs) but simplified for codegen: no
/// function-frame locals, no memoization.
pub(super) fn expr_is_real(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Real(_) => true,
        Expr::Lit(v) => v.real,
        Expr::Sig(sid) => sig_is_real(flat, *sid),
        Expr::Signed(e) | Expr::Stream { e, .. } => expr_is_real(flat, e),
        Expr::Sel { e, msb, lsb } => sel_is_real(flat, e, msb, lsb),
        Expr::Idx { e, .. } => {
            if let Expr::Sig(sid) = &**e {
                sig_is_real(flat, *sid)
            } else {
                false
            }
        }
        Expr::Bin { op, l, r } => {
            let lr = expr_is_real(flat, l);
            let rr = expr_is_real(flat, r);
            matches!(
                op,
                BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Mod
                    | BinOp::Rem
                    | BinOp::Pow
            ) && (lr || rr)
        }
        Expr::Un { op, e } => {
            matches!(op, UnOp::Neg | UnOp::Pos | UnOp::Abs) && expr_is_real(flat, e)
        }
        Expr::Resize { e, .. } => expr_is_real(flat, e),
        Expr::Cond { c, t, e } => {
            expr_is_real(flat, c) || expr_is_real(flat, t) || expr_is_real(flat, e)
        }
        // A call is real-typed when its function returns `real`. Only
        // AOT-supported functions resolve here; an unsupported one never
        // reaches codegen (the check stage rejects the call first).
        Expr::Call { name, args, .. } => {
            let arg_real = |arg: &Expr| expr_is_real(flat, arg);
            super::funcall::find_function(flat, name, args, &arg_real)
                .and_then(|idx| flat.functions.get(idx))
                .is_some_and(|f| f.ret_ty == "real")
        }
        _ => false,
    }
}

/// Whether a constant part-select reads a real-typed record field.
/// Mirrors the interpreter's `sel_real_len`: checks the signal's
/// `real_ranges` for the selected bit range.
fn sel_is_real(flat: &Flat, e: &Expr, msb: &Expr, lsb: &Expr) -> bool {
    let (Some(m), Some(l)) = (const_bound(msb), const_bound(lsb)) else {
        return false;
    };
    let Some((root, m, l)) = const_sel_chain(flat, e, m, l) else {
        return false;
    };
    let Expr::Sig(sid) = root else {
        return false;
    };
    flat.signals
        .get(*sid as usize)
        .is_some_and(|s| s.real_ranges.iter().any(|&(lo, hi)| lo == l && hi == m))
}

/// Constant bound of a select expression (literal or constant arithmetic).
fn const_bound(e: &Expr) -> Option<u32> {
    if let Expr::Lit(v) = e {
        return v.to_u64().map(|x| x as u32);
    }
    if let Expr::Bin { op, l, r } = e {
        let (a, b) = (const_bound(l)?, const_bound(r)?);
        return match op {
            BinOp::Add => a.checked_add(b),
            BinOp::Sub => a.checked_sub(b),
            BinOp::Mul => a.checked_mul(b),
            BinOp::Div => a.checked_div(b),
            _ => None,
        };
    }
    None
}

/// Root signal and absolute bit range of a constant select chain.
/// Mirrors the interpreter's `const_sel_chain`.
fn const_sel_chain<'a>(
    flat: &Flat,
    base: &'a Expr,
    m: u32,
    l: u32,
) -> Option<(&'a Expr, u32, u32)> {
    match base {
        Expr::Sig(_) => Some((base, m, l)),
        Expr::Sel {
            e: inner,
            msb: m1,
            lsb: l1,
        } => {
            let (root, _, bl) = const_sel_chain(flat, inner, const_bound(m1)?, const_bound(l1)?)?;
            Some((root, bl + m, bl + l))
        }
        Expr::Call { name, args, .. }
            if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 =>
        {
            let Expr::Sig(_) = &args[0] else {
                return None;
            };
            let idx = const_bound(&args[1])?;
            let w = const_bound(&args[2])?.max(1);
            Some((&args[0], idx * w + m, idx * w + l))
        }
        Expr::Idx { e, i } => {
            let Expr::Sig(sid) = &**e else {
                return None;
            };
            if flat
                .signals
                .get(*sid as usize)
                .is_some_and(|sig| sig.mem.is_some())
            {
                return Some((&**e, m, l));
            }
            let idx = const_bound(i)?;
            let row_w = flat
                .signals
                .get(*sid as usize)
                .map(|sig| sig.width.max(1) as u32)
                .unwrap_or(1);
            Some((&**e, idx * row_w + m, idx * row_w + l))
        }
        _ => None,
    }
}

/// Whether a binary operator is a real arithmetic op (propagates realness).
pub(super) fn is_real_arith(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Rem | BinOp::Pow
    )
}

/// Whether a binary operator is a real comparison op (yields 1-bit result).
pub(super) fn is_real_compare(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
    )
}

/// Whether a unary operator is valid on a real operand.
pub(super) fn is_real_unop(op: UnOp) -> bool {
    matches!(op, UnOp::Neg | UnOp::Pos | UnOp::Abs)
}

/// Width override for real-typed expressions: 64 for f64 values, 1 for
/// comparisons. Returns `None` for non-real expressions.
pub(super) fn expr_width_override(flat: &Flat, e: &Expr) -> Option<usize> {
    if !expr_is_real(flat, e) {
        return None;
    }
    if let Expr::Bin { op, .. } = e {
        if is_real_compare(*op) {
            return Some(1);
        }
    }
    Some(64)
}

/// Check an expression for real-operand validity, including operand
/// recursion. Returns `None` for non-real expressions (caller continues
/// with integer checks), `Some(result)` for real-typed binop/unop nodes.
pub(super) fn check_real_expr(flat: &Flat, e: &Expr) -> Option<Result<(), String>> {
    match e {
        Expr::Un { op, e: inner } => {
            if !expr_is_real(flat, inner) {
                return None;
            }
            if !is_real_unop(*op) {
                return Some(Err(format!("unop '{op:?}' on real operand")));
            }
            Some(super::check::check_expr(flat, inner))
        }
        Expr::Bin { op, l, r } => {
            if !expr_is_real(flat, l) && !expr_is_real(flat, r) {
                return None;
            }
            if !is_real_arith(*op) && !is_real_compare(*op) {
                return Some(Err(format!("binop '{op:?}' on real operand")));
            }
            Some(super::check::check_expr(flat, l).and_then(|_| super::check::check_expr(flat, r)))
        }
        _ => None,
    }
}

/// The `$mathreal::` ops the AOT emits natively, mirroring
/// `hdl_ir::math_real_call`'s table: (op, Rust f64 method). `arctan` is
/// arity-polymorphic — the one-arg form is the quadrant-fixed
/// `atan2(y, 1.0)`.
const MATHREAL_OPS: &[(&str, &str)] = &[
    ("sqrt", "sqrt"),
    ("log", "ln"),
    ("log2", "log2"),
    ("log10", "log10"),
    ("exp", "exp"),
    ("sin", "sin"),
    ("cos", "cos"),
    ("tan", "tan"),
    ("arcsin", "asin"),
    ("arccos", "acos"),
    ("arctanh", "atanh"),
    ("floor", "floor"),
    ("ceil", "ceil"),
    ("round", "round"),
    ("trunc", "trunc"),
];

/// Resolve a `$mathreal::` call name to its Rust f64 method, or `None`
/// when the op/arity is outside the builtin table (the check stage
/// rejects those, so codegen never sees one).
pub(super) fn mathreal_op(name: &str, nargs: usize) -> Option<&'static str> {
    let op = name.strip_prefix(hdl_ir::internal_names::NS_MATHREAL)?;
    if op == "arctan" {
        return (1..=2).contains(&nargs).then_some("atan2");
    }
    MATHREAL_OPS
        .iter()
        .find(|(o, _)| *o == op)
        .filter(|_| nargs == 1)
        .map(|(_, method)| *method)
}

impl Codegen<'_> {
    /// Whether `e` is real-typed, in function-body context or out.
    /// Function bodies classify over the function's own slot typing (see
    /// `funcall::expr_is_real`); everything else over `flat.signals`.
    pub(super) fn expr_is_real(&self, e: &Expr) -> bool {
        super::funcall::expr_is_real(self, e)
    }

    /// If `e` is real-typed, return the u64 bit-pattern code; else `None`.
    pub(super) fn try_gen_expr_real(&self, e: &Expr) -> Option<String> {
        let ty = self.ty;
        self.expr_is_real(e)
            .then(|| format!("({}).to_bits() as {ty}", self.gen_operand_f64(e)))
    }

    /// If this is a comparison with real operands, return the u64 code.
    pub(super) fn try_gen_bin_real_compare(&self, op: BinOp, l: &Expr, r: &Expr) -> Option<String> {
        ((self.expr_is_real(l) || self.expr_is_real(r)) && is_real_compare(op))
            .then(|| self.gen_bin_real_compare(op, l, r))
    }

    /// Generate an f64 expression for any operand (real or integer).
    /// Real-typed operands decode their bit pattern; integer operands
    /// convert as signed at their own width (matching the interpreter's
    /// `operand_f64_flagged`).
    pub(super) fn gen_operand_f64(&self, e: &Expr) -> String {
        // A real field select first: the whole node classifies real, and
        // falling through to gen_expr would re-enter the real intercept
        // on it (#1027 cycle). The selected 64 bits are the f64 pattern.
        if let Expr::Sel { .. } = e {
            if self.expr_is_real(e) {
                if let Expr::Sel { e: base, msb, lsb } = e {
                    let code = self.gen_sel(base, msb, lsb);
                    return format!("f64::from_bits(({code}) as u64)");
                }
            }
        }
        match e {
            Expr::Real(x) => format!("{}_f64", x),
            // A folded real literal carries the IEEE-754 pattern in its
            // bit value (`Value::real`), not a decimal form.
            Expr::Lit(v) if v.real => {
                format!(
                    "f64::from_bits({:#x}_u64)",
                    super::codegen::value_to_u128(v) as u64
                )
            }
            // In a function body the reference is a frame slot local; the
            // classifier decides whether its bits decode as f64.
            Expr::Sig(sid) if self.expr_is_real(e) => {
                let code = self.gen_sig_ref(*sid);
                format!("f64::from_bits(({code}) as u64)")
            }
            Expr::Call { name, args, shapes } if self.expr_is_real(e) => {
                // The builtin transcendentals emit the native f64 op; a
                // user call returns the raw ret-slot bits (the real
                // return codegen stores `to_bits()`), decoded here
                // instead of re-entering gen_expr, which would cycle back
                // through the real intercept on this same call.
                if let Some(method) = mathreal_op(name, args.len()) {
                    return self.gen_mathreal(method, args);
                }
                let bits = self.gen_user_call(name, args, shapes);
                format!("f64::from_bits(({bits}) as u64)")
            }
            Expr::Bin { op, l, r } if self.expr_is_real(e) => self.gen_bin_real(*op, l, r),
            Expr::Un { op, e: inner } if self.expr_is_real(e) => self.gen_un_real(*op, inner),
            Expr::Cond { c, t, e: els } if self.expr_is_real(e) => {
                let c_code = self.gen_expr(c);
                let t_code = self.gen_operand_f64(t);
                let e_code = self.gen_operand_f64(els);
                format!("if ({c_code}) != 0 {{ {t_code} }} else {{ {e_code} }}")
            }
            Expr::Signed(inner) | Expr::Stream { e: inner, .. } => self.gen_operand_f64(inner),
            Expr::Resize { e: inner, .. } if self.expr_is_real(inner) => {
                self.gen_operand_f64(inner)
            }
            _ => {
                let code = self.gen_expr(e);
                let width = self.expr_width(e);
                self.gen_int_to_f64(&code, width)
            }
        }
    }

    /// Emit a `$mathreal::` call as the native f64 op. Operands decode
    /// through `gen_operand_f64` — the interpreter's `operand_f64_flagged`
    /// parity — and the result stays unflushed: `math_real_call` does not
    /// FTZ, so neither does this. Out-of-domain results (sqrt of a
    /// negative) surface as NaN where the interpreter folds to X — the
    /// 2-state model's edge semantics.
    pub(super) fn gen_mathreal(&self, method: &str, args: &[Expr]) -> String {
        let mut vals = args.iter().map(|a| self.gen_operand_f64(a));
        let first = vals.next().unwrap_or_else(|| "0.0_f64".to_string());
        if method == "atan2" && args.len() == 2 {
            let second = vals.next().unwrap_or_else(|| "1.0_f64".to_string());
            return format!("({first}).atan2({second})");
        }
        format!("({first}).{method}()")
    }

    /// Convert an integer expression to f64, decoding as signed at the
    /// given width (matching the interpreter's sign-aware conversion).
    fn gen_int_to_f64(&self, code: &str, width: usize) -> String {
        if width == 0 || width >= 64 {
            return format!("({code} as i64) as f64");
        }
        let shift = 64 - width;
        format!("((({code}) << {shift}) as i64 >> {shift}) as f64")
    }

    /// Generate f64 code for a real-typed binary arithmetic operation.
    /// Returns an f64 expression (caller wraps with `.to_bits()`).
    pub(super) fn gen_bin_real(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        self.uses_real.set(true);
        let lhs = self.gen_operand_f64(l);
        let rhs = self.gen_operand_f64(r);
        match op {
            BinOp::Add => format!("hdl_ftz({lhs} + {rhs})"),
            BinOp::Sub => format!("hdl_ftz({lhs} - {rhs})"),
            BinOp::Mul => format!("hdl_ftz({lhs} * {rhs})"),
            BinOp::Div => format!("hdl_ftz({lhs} / {rhs})"),
            BinOp::Mod | BinOp::Rem => format!("hdl_ftz({lhs} % {rhs})"),
            BinOp::Pow => format!("hdl_ftz({lhs}.powf({rhs}))"),
            _ => "0.0_f64".to_string(),
        }
    }

    /// Generate code for a comparison with real operands.
    /// Returns a `u64` expression (0 or 1), matching the interpreter's
    /// 1-bit comparison result.
    pub(super) fn gen_bin_real_compare(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let ty = self.ty;
        let lhs = self.gen_operand_f64(l);
        let rhs = self.gen_operand_f64(r);
        match op {
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({lhs} != {rhs})"),
            BinOp::Lt => format!("{ty}::from({lhs} < {rhs})"),
            BinOp::Le => format!("{ty}::from({lhs} <= {rhs})"),
            BinOp::Gt => format!("{ty}::from({lhs} > {rhs})"),
            BinOp::Ge => format!("{ty}::from({lhs} >= {rhs})"),
            _ => format!("0{ty}"),
        }
    }

    /// Generate f64 code for a real-typed unary operation.
    /// Returns an f64 expression (caller wraps with `.to_bits()`).
    pub(super) fn gen_un_real(&self, op: UnOp, e: &Expr) -> String {
        let inner = self.gen_operand_f64(e);
        match op {
            UnOp::Neg => format!("(-{inner})"),
            UnOp::Pos => inner,
            UnOp::Abs => format!("{inner}.abs()"),
            _ => "0.0_f64".to_string(),
        }
    }
}
