use hdl_ir::value::BinOp;
use hdl_ir::Expr;

pub(super) fn fold(l: &Expr, r: &Expr) -> Option<u128> {
    let left = super::const_abs::eval(l)?;
    let right = super::const_abs::eval(r)?;
    eval_operands(left, right).map(|operand| operand.value)
}

/// Exact constant exponentiation over evaluated operands, mirroring the
/// kernel's signed path (`eval_bin_signed` falls through to
/// `Value::binop(Pow)` on the per-signedness-extended patterns): both sides
/// extend to the result width per their own signedness and the binary
/// exponentiation wraps at that width, so a signed negative exponent reads
/// as its sign-extended pattern exactly like the kernel's u64 reading.
/// Widths over 64 bits stay rejected so those forms keep their explicit
/// interpreter fallback.
pub(super) fn eval_operands(
    left: super::const_abs::Operand,
    right: super::const_abs::Operand,
) -> Option<super::const_abs::Operand> {
    let width = left.width.max(right.width).max(1);
    if width > 64 {
        return None;
    }
    let mask = if width == 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    };
    let mut result = 1u64;
    let mut base = (left.extended_value(width)? as u64) & mask;
    let mut exponent = (right.extended_value(width)? as u64) & mask;
    while exponent > 0 {
        if exponent & 1 == 1 {
            result = result.wrapping_mul(base) & mask;
        }
        base = base.wrapping_mul(base) & mask;
        exponent >>= 1;
    }
    Some(super::const_abs::Operand {
        value: u128::from(result),
        width,
        signed: left.signed && right.signed,
    })
}

pub(super) fn contains(e: &Expr) -> bool {
    match e {
        Expr::Bin { op: BinOp::Pow, .. } => true,
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. } => contains(e),
        Expr::Bin { l, r, .. } => contains(l) || contains(r),
        Expr::Cond { c, t, e } => contains(c) || contains(t) || contains(e),
        Expr::Concat(parts) | Expr::Call { args: parts, .. } => parts.iter().any(contains),
        Expr::Sel { e, msb, lsb } => contains(e) || contains(msb) || contains(lsb),
        Expr::Idx { e, i } => contains(e) || contains(i),
        Expr::Replicate { count, e } => contains(count) || contains(e),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
