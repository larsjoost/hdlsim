use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::Expr;

#[derive(Clone, Copy)]
pub(super) struct Operand {
    value: u128,
    pub(super) width: usize,
    pub(super) signed: bool,
}

impl Operand {
    pub(super) fn masked_value(&self) -> u128 {
        self.value & mask(self.width)
    }
}

pub(super) fn fold(e: &Expr) -> Option<u128> {
    abs(eval(e)?).map(|operand| operand.value)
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
        UnOp::Abs => abs(operand),
        _ => None,
    }
}

fn eval_bin(op: BinOp, l: &Expr, r: &Expr) -> Option<Operand> {
    let left = eval(l)?;
    let right = eval(r)?;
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
    if (left.signed || right.signed) && (left.width != width || right.width != width) {
        return None;
    }
    let left_value = left.value & mask(left.width);
    let right_value = right.value & mask(right.width);
    let value = (match op {
        BinOp::Add => left_value.wrapping_add(right_value),
        BinOp::Sub => left_value.wrapping_sub(right_value),
        BinOp::Mul => left_value.wrapping_mul(right_value),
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

fn abs(operand: Operand) -> Option<Operand> {
    let mask = mask(operand.width);
    let value = operand.value & mask;
    let sign = 1u128 << (operand.width - 1);
    if value & sign == 0 {
        return Some(Operand { value, ..operand });
    }
    if !operand.signed {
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

#[cfg(test)]
mod tests;
