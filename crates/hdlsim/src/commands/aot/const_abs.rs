use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::Expr;

#[derive(Clone, Copy)]
pub(super) struct Operand {
    pub(super) value: u128,
    pub(super) width: usize,
    pub(super) signed: bool,
}

impl Operand {
    pub(super) fn masked_value(&self) -> u128 {
        self.value & mask(self.width)
    }

    pub(super) fn extended_value(&self, width: usize) -> Option<u128> {
        if width < self.width || width > 64 {
            return None;
        }
        let value = self.masked_value();
        let sign = 1u128 << (self.width - 1);
        if self.signed && value & sign != 0 {
            Some(value | (mask(width) ^ mask(self.width)))
        } else {
            Some(value)
        }
    }
}

pub(super) fn fold(e: &Expr) -> Option<u128> {
    abs(eval(e)?, matches!(e, Expr::Lit(_))).map(|operand| operand.value)
}

pub(super) fn eval(e: &Expr) -> Option<Operand> {
    let operand = match e {
        Expr::Lit(v) if v.is_known() && !v.real => Operand {
            value: super::codegen::value_to_u128(v),
            width: v.width(),
            signed: false,
        },
        Expr::Signed(inner) => {
            let mut operand = eval(inner)?;
            operand.signed = true;
            operand
        }
        Expr::Un { op, e } => eval_un(*op, e)?,
        Expr::Bin { op, l, r } => eval_bin(*op, l, r)?,
        _ => return None,
    };
    (operand.width > 0 && operand.width <= 64).then_some(operand)
}

fn eval_un(op: UnOp, e: &Expr) -> Option<Operand> {
    let operand = eval(e)?;
    let mask = mask(operand.width);
    match op {
        UnOp::Pos => Some(operand),
        UnOp::Neg => Some(Operand {
            value: operand.value.wrapping_neg() & mask,
            ..operand
        }),
        UnOp::BNot => Some(Operand {
            value: !operand.value & mask,
            ..operand
        }),
        UnOp::Abs => abs(operand, false),
        _ => None,
    }
}

fn eval_bin(op: BinOp, l: &Expr, r: &Expr) -> Option<Operand> {
    let left = eval(l)?;
    let right = eval(r)?;
    if op == BinOp::Pow {
        return super::const_pow::eval_operands(left, right);
    }
    if matches!(op, BinOp::BAnd | BinOp::BOr | BinOp::BXor) && left.width != right.width {
        return None;
    }
    let width = if op == BinOp::Mul {
        left.width.saturating_add(right.width).saturating_add(1)
    } else {
        left.width.max(right.width)
    };
    if width == 0 || width > 64 {
        return None;
    }
    let extend_left = op == BinOp::Add && left.signed && !right.signed && left.width < width;
    if (left.signed || right.signed)
        && (left.width != width || right.width != width)
        && !extend_left
    {
        return None;
    }
    let left_value = bin_operand_value(left, width, extend_left)?;
    let right_value = right.value & mask(right.width);
    if matches!(op, BinOp::Div | BinOp::Mod | BinOp::Rem)
        && (left.signed || right.signed || right_value == 0)
    {
        return None;
    }
    let value = (match op {
        BinOp::Add => left_value.wrapping_add(right_value),
        BinOp::Sub => left_value.wrapping_sub(right_value),
        BinOp::Mul => left_value.wrapping_mul(right_value),
        BinOp::Div => left_value / right_value,
        BinOp::Mod | BinOp::Rem => left_value % right_value,
        BinOp::BAnd => left_value & right_value,
        BinOp::BOr => left_value | right_value,
        BinOp::BXor => left_value ^ right_value,
        _ => return None,
    }) & mask(width);
    Some(Operand {
        value,
        width,
        signed: left.signed && right.signed,
    })
}

fn bin_operand_value(operand: Operand, width: usize, extend: bool) -> Option<u128> {
    if extend {
        operand.extended_value(width)
    } else {
        Some(operand.value & mask(operand.width))
    }
}

fn abs(operand: Operand, allow_unsigned: bool) -> Option<Operand> {
    let mask = mask(operand.width);
    let value = operand.value & mask;
    let sign = 1u128 << (operand.width - 1);
    if value & sign == 0 {
        return Some(Operand { value, ..operand });
    }
    if !operand.signed && !allow_unsigned {
        return None;
    }
    Some(Operand {
        value: value.wrapping_neg() & mask,
        ..operand
    })
}

fn mask(width: usize) -> u128 {
    (1u128 << width) - 1
}

/// True if the expression tree contains an `Abs` unary operator
/// anywhere. Used by check_caps to reject nested/inexact constant abs.
pub(super) fn contains_abs(e: &Expr) -> bool {
    match e {
        Expr::Un { op: UnOp::Abs, .. } => true,
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. } => contains_abs(e),
        Expr::Bin { l, r, .. } => contains_abs(l) || contains_abs(r),
        Expr::Cond { c, t, e } => contains_abs(c) || contains_abs(t) || contains_abs(e),
        Expr::Concat(parts) | Expr::Call { args: parts, .. } => parts.iter().any(contains_abs),
        Expr::Sel { e, msb, lsb } => contains_abs(e) || contains_abs(msb) || contains_abs(lsb),
        Expr::Idx { e, i } => contains_abs(e) || contains_abs(i),
        Expr::Replicate { count, e } => contains_abs(count) || contains_abs(e),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
