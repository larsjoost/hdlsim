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
        if width < self.width || width > 128 {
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
    // Value::abs always reads two's complement signed, matching gen_abs.
    abs(eval(e)?, true).map(|operand| operand.value)
}

pub(super) fn eval(e: &Expr) -> Option<Operand> {
    eval_with_limit(e, 64)
}

pub(super) fn eval_wide(e: &Expr) -> Option<Operand> {
    eval_with_limit(e, 128)
}

fn eval_with_limit(e: &Expr, limit: usize) -> Option<Operand> {
    let operand = match e {
        Expr::Lit(v) if v.is_known() && !v.real => Operand {
            value: super::codegen::value_to_u128(v),
            width: v.width(),
            signed: false,
        },
        Expr::Signed(inner) => {
            let mut operand = eval_with_limit(inner, limit)?;
            operand.signed = true;
            operand
        }
        Expr::Un { op, e } => eval_un(*op, e, limit)?,
        Expr::Bin { op, l, r } => eval_bin(*op, l, r, limit)?,
        _ => return None,
    };
    (operand.width > 0 && operand.width <= limit).then_some(operand)
}

fn eval_un(op: UnOp, e: &Expr, limit: usize) -> Option<Operand> {
    let operand = eval_with_limit(e, limit)?;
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
        // Logical not: 1 bit, 1 iff the operand is zero (kernel `unop`);
        // the signed flag passes through the operand like every kernel
        // unary op (type_flags.rs), so a signed not result sign-extends
        // inside a signed parent.
        UnOp::Not => Some(Operand {
            value: u128::from(operand.masked_value() == 0),
            width: 1,
            signed: operand.signed,
        }),
        UnOp::Abs => abs(operand, true),
        // Reductions produce 1 bit, folding with the operator's identity
        // like the kernel's `reduce` (AND seed 1, OR/XOR seed 0, inverted
        // for the negated forms); the signed flag passes through the
        // operand like every kernel unary op (type_flags.rs), so a signed
        // reduction result sign-extends inside a signed parent.
        UnOp::RedAnd
        | UnOp::RedNand
        | UnOp::RedOr
        | UnOp::RedNor
        | UnOp::RedXor
        | UnOp::RedXnor => {
            let value = operand.masked_value();
            let bit = match op {
                UnOp::RedAnd => value == mask,
                UnOp::RedNand => value != mask,
                UnOp::RedOr => value != 0,
                UnOp::RedNor => value == 0,
                UnOp::RedXor => value.count_ones() % 2 == 1,
                _ => value.count_ones() % 2 == 0,
            };
            Some(Operand {
                value: u128::from(bit),
                width: 1,
                signed: operand.signed,
            })
        }
    }
}

fn eval_bin(op: BinOp, l: &Expr, r: &Expr, limit: usize) -> Option<Operand> {
    let left = eval_with_limit(l, limit)?;
    let right = eval_with_limit(r, limit)?;
    if op == BinOp::Pow {
        return super::const_pow::eval_operands(left, right, limit);
    }
    if is_compare(op) {
        return eval_compare(op, left, right);
    }
    if super::const_shift::is_shift(op) {
        return super::const_shift::eval_shift(op, left, right);
    }
    let width = if op == BinOp::Mul {
        left.width.saturating_add(right.width).saturating_add(1)
    } else {
        left.width.max(right.width)
    };
    if width == 0 || width > limit {
        return None;
    }
    if matches!(op, BinOp::BAnd | BinOp::BOr | BinOp::BXor) && left.width != right.width {
        return eval_mixed_bitwise(op, left, right, width);
    }
    if matches!(op, BinOp::Div | BinOp::Mod | BinOp::Rem) {
        return eval_divrem(op, left, right, width);
    }
    if op == BinOp::Mul && (left.signed || right.signed) {
        return eval_signed_mul(left, right, width);
    }
    if matches!(op, BinOp::Add | BinOp::Sub) && (left.signed || right.signed) {
        return eval_signed_add_sub(op, left, right, width);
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

fn eval_mixed_bitwise(op: BinOp, left: Operand, right: Operand, width: usize) -> Option<Operand> {
    if !left.signed && !right.signed {
        return None;
    }
    let left_value = left.extended_value(width)?;
    let right_value = right.extended_value(width)?;
    let value = match op {
        BinOp::BAnd => left_value & right_value,
        BinOp::BOr => left_value | right_value,
        BinOp::BXor => left_value ^ right_value,
        _ => return None,
    };
    Some(Operand {
        value: value & mask(width),
        width,
        signed: left.signed && right.signed,
    })
}

/// Constant Div/Mod/Rem. Unsigned operands keep the plain u64 readings;
/// a signed side takes the kernel's signed path (hdl-sim `eval_bin_signed` /
/// `signed_muldiv`): each operand extends to the result width per its own
/// signedness, both read as two's-complement i128, `rem` truncates toward
/// zero and `mod` carries the divisor's sign (LRM 7.2.5). Zero divisors
/// stay rejected so the interpreter keeps its explicit fallback.
fn eval_divrem(op: BinOp, left: Operand, right: Operand, width: usize) -> Option<Operand> {
    let signed = left.signed && right.signed;
    if !left.signed && !right.signed {
        let left_value = left.value & mask(left.width);
        let right_value = right.value & mask(right.width);
        if right_value == 0 {
            return None;
        }
        let value = match op {
            BinOp::Div => left_value / right_value,
            _ => left_value % right_value,
        } & mask(width);
        return Some(Operand {
            value,
            width,
            signed,
        });
    }
    let a = signed_read(left.extended_value(width)?, width);
    let b = signed_read(right.extended_value(width)?, width);
    if b == 0 {
        return None;
    }
    let value = match op {
        BinOp::Div => a.checked_div(b)?,
        BinOp::Rem => a.checked_rem(b)?,
        _ => {
            let r = a.checked_rem(b)?;
            if r != 0 && ((r < 0) != (b < 0)) {
                r + b
            } else {
                r
            }
        }
    };
    Some(Operand {
        value: (value as u128) & mask(width),
        width,
        signed,
    })
}

/// True for the compare operators, whose folder result is 1 bit.
fn is_compare(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
    )
}

/// Constant compares mirror the kernel: the result is 1 bit and carries
/// the `ls && rs` signed flag (`type_flags.rs::bin_flags_len`), so a signed
/// compare result sign-extends inside a signed parent op. A signed side
/// takes the kernel's signed path (`eval_bin_signed`/`signed_cmp`): both
/// operands extend to the wider width per their own signedness and compare
/// as two's-complement i128. Otherwise the masked patterns compare
/// unsigned, mirroring `compare_eq`/`compare_ord` zero-extension (masked
/// values stay below 2^64, so the i128 readings order identically).
fn eval_compare(op: BinOp, left: Operand, right: Operand) -> Option<Operand> {
    let width = left.width.max(right.width);
    let (a, b) = if left.signed || right.signed {
        (
            signed_read(left.extended_value(width)?, width),
            signed_read(right.extended_value(width)?, width),
        )
    } else {
        (left.masked_value() as i128, right.masked_value() as i128)
    };
    let value = match op {
        BinOp::Eq | BinOp::EqStrict => a == b,
        BinOp::Ne | BinOp::NeStrict => a != b,
        BinOp::Lt => a < b,
        BinOp::Le => a <= b,
        BinOp::Gt => a > b,
        _ => a >= b,
    };
    Some(Operand {
        value: u128::from(value),
        width: 1,
        signed: left.signed && right.signed,
    })
}

/// Two's-complement reading of a `width`-bit pattern, mirroring the kernel's
/// `Value::to_i128_signed(width)` (the sign bit is bit `width - 1`).
fn signed_read(value: u128, width: usize) -> i128 {
    ((value << (128 - width)) as i128) >> (128 - width)
}

/// Signed constant Mul mirrors the kernel's `signed_muldiv`: each operand
/// extends to the L+R+1 result width per its own signedness (the width
/// strictly exceeds both operand widths, so an unsigned side always reads
/// non-negative) and the wrapping i128 product keeps its low `width` bits.
fn eval_signed_mul(left: Operand, right: Operand, width: usize) -> Option<Operand> {
    let a = signed_read(left.extended_value(width)?, width);
    let b = signed_read(right.extended_value(width)?, width);
    Some(Operand {
        value: (a.wrapping_mul(b) as u128) & mask(width),
        width,
        signed: left.signed && right.signed,
    })
}

/// Signed constant Add/Sub mirrors the kernel's `eval_bin_signed` i128 arm:
/// each operand extends to the result width per its own signedness and the
/// wrapping sum keeps the low `width` bits (two's-complement addition is
/// mod 2^width, so the pattern sum matches the i128 reading exactly).
fn eval_signed_add_sub(op: BinOp, left: Operand, right: Operand, width: usize) -> Option<Operand> {
    let a = left.extended_value(width)?;
    let b = right.extended_value(width)?;
    let value = match op {
        BinOp::Add => a.wrapping_add(b),
        _ => a.wrapping_sub(b),
    } & mask(width);
    Some(Operand {
        value,
        width,
        signed: left.signed && right.signed,
    })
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
    if width == 128 {
        u128::MAX
    } else {
        (1u128 << width) - 1
    }
}

/// True if the expression tree contains a node matching `hit` anywhere.
fn contains_where(e: &Expr, hit: &impl Fn(&Expr) -> bool) -> bool {
    if hit(e) {
        return true;
    }
    match e {
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. } => contains_where(e, hit),
        Expr::Bin { l, r, .. } => contains_where(l, hit) || contains_where(r, hit),
        Expr::Cond { c, t, e } => {
            contains_where(c, hit) || contains_where(t, hit) || contains_where(e, hit)
        }
        Expr::Concat(parts) | Expr::Call { args: parts, .. } => {
            parts.iter().any(|p| contains_where(p, hit))
        }
        Expr::Sel { e, msb, lsb } => {
            contains_where(e, hit) || contains_where(msb, hit) || contains_where(lsb, hit)
        }
        Expr::Idx { e, i } => contains_where(e, hit) || contains_where(i, hit),
        Expr::Replicate { count, e } => contains_where(count, hit) || contains_where(e, hit),
        _ => false,
    }
}

/// True if the expression tree contains an `Abs` unary operator
/// anywhere. Used by check_caps to reject nested/inexact constant abs.
pub(super) fn contains_abs(e: &Expr) -> bool {
    contains_where(e, &|e| matches!(e, Expr::Un { op: UnOp::Abs, .. }))
}

/// True if the expression tree contains a Div/Mod/Rem operator anywhere.
/// Used by const_eval to route whole trees through the exact folder: the
/// folder masks at the expression width like the kernel, while const_eval's
/// own arms read unmasked patterns.
pub(super) fn contains_divrem(e: &Expr) -> bool {
    contains_where(e, &|e| {
        matches!(
            e,
            Expr::Bin {
                op: BinOp::Div | BinOp::Mod | BinOp::Rem,
                ..
            }
        )
    })
}

/// True for the binary operators the exact folder evaluates.
fn is_folder_bin(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Rem
            | BinOp::Pow
            | BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
    ) || is_compare(op)
        || super::const_shift::is_shift(op)
}

/// True for the unary operators the exact folder evaluates.
fn is_folder_un(op: UnOp) -> bool {
    matches!(
        op,
        UnOp::Neg
            | UnOp::Pos
            | UnOp::BNot
            | UnOp::Not
            | UnOp::Abs
            | UnOp::RedAnd
            | UnOp::RedNand
            | UnOp::RedOr
            | UnOp::RedNor
            | UnOp::RedXor
            | UnOp::RedXnor
    )
}

/// True if the expression tree contains an operator the exact folder
/// evaluates (arithmetic, bitwise, compares, shifts, reductions, pow, and
/// the folder's unary ops).
pub(super) fn contains_arith(e: &Expr) -> bool {
    contains_where(e, &|e| {
        matches!(e, Expr::Bin { op, .. } if is_folder_bin(*op))
            || matches!(e, Expr::Un { op, .. } if is_folder_un(*op))
    })
}

/// Upper bound of the exact folder's result width for a tree, mirroring the
/// folder's own width rules (Mul widens to L+R+1, compares and reductions
/// produce 1 bit, shifts keep the left width, everything else takes the
/// wider operand). Anything outside the folder's
/// node set yields `usize::MAX` so callers conservatively keep their
/// previous behavior. Used to keep trees wider than the folder's 64-bit cap
/// on their previous const_eval path (e.g. VHDL integer Mul widening past
/// 64 bits). Compares and logical not are deliberately bound to 1, not the
/// wider operand: wide-operand forms then route into the folder and reject
/// (the folder caps operands at 64 bits), keeping the safe fallback instead
/// of re-opening const_eval's unmasked own-arm edge — 65–128-bit literal
/// compares and nots trade their exact own-arm fold for that fallback.
pub(super) fn width_upper_bound(e: &Expr) -> usize {
    match e {
        Expr::Lit(v) if v.is_known() && !v.real => v.width(),
        Expr::Signed(e) => width_upper_bound(e),
        Expr::Un {
            op: UnOp::Neg | UnOp::Pos | UnOp::BNot | UnOp::Abs,
            e,
        } => width_upper_bound(e),
        Expr::Bin {
            op: BinOp::Mul,
            l,
            r,
        } => width_upper_bound(l)
            .saturating_add(width_upper_bound(r))
            .saturating_add(1),
        Expr::Bin {
            op:
                BinOp::Add
                | BinOp::Sub
                | BinOp::Div
                | BinOp::Mod
                | BinOp::Rem
                | BinOp::Pow
                | BinOp::BAnd
                | BinOp::BOr
                | BinOp::BXor,
            l,
            r,
        } => width_upper_bound(l).max(width_upper_bound(r)),
        Expr::Un {
            op:
                UnOp::RedAnd
                | UnOp::RedNand
                | UnOp::RedOr
                | UnOp::RedNor
                | UnOp::RedXor
                | UnOp::RedXnor
                | UnOp::Not,
            ..
        } => 1,
        Expr::Bin { op, l, .. } if super::const_shift::is_shift(*op) => width_upper_bound(l),
        Expr::Bin { op, .. } if is_compare(*op) => 1,
        _ => usize::MAX,
    }
}

/// True if the expression tree contains a node outside the exact folder's
/// support (selects, calls, real literals, ...). Trees
/// with such nodes keep const_eval's own arms; pure folder-supported trees
/// (literals, `Signed` wrappers, and the folder's unary/binary operators)
/// let the folder be authoritative, including its rejections (mixed-width
/// bitwise X-extension, wide forms, zero divisors) that the two-state own
/// arms would get wrong.
pub(super) fn contains_nonfolder(e: &Expr) -> bool {
    contains_where(e, &|e| {
        !matches!(e, Expr::Lit(v) if v.is_known() && !v.real)
            && !matches!(e, Expr::Signed(_))
            && !matches!(e, Expr::Un { op, .. } if is_folder_un(*op))
            && !matches!(e, Expr::Bin { op, .. } if is_folder_bin(*op))
    })
}

pub(super) fn const_eval(e: &Expr) -> Option<u128> {
    // Arithmetic trees within the folder's 64-bit cap let the exact folder
    // be authoritative: it masks at the expression width like the kernel and
    // mirrors the kernel's signedness model (`Signed` wrappers, per-operand
    // extension, `ls && rs` result flags), and its rejections (mixed-width
    // bitwise X-extension, zero divisors, wide forms) are cases the
    // two-state arms below would get wrong. Wider trees (e.g. VHDL integer
    // Mul widening past 64 bits) and trees with non-folder nodes keep the
    // routes and arms below.
    if contains_arith(e) && !contains_nonfolder(e) && width_upper_bound(e) <= 64 {
        return eval(e).map(|operand| operand.masked_value());
    }
    // Pow trees use the exact folder through 128 bits; div/mod/rem trees
    // retain the 64-bit cap. Both mask at the expression width like the
    // kernel, while the arms below read unmasked patterns.
    if super::const_pow::contains(e) {
        return eval_wide(e).map(|operand| operand.masked_value());
    }
    if contains_divrem(e) {
        return eval(e).map(|operand| operand.masked_value());
    }
    match e {
        Expr::Lit(v) => Some(super::codegen::value_to_u128(v)),
        // Signed is transparent for value evaluation: the interpreter's
        // eval_tree no-ops Expr::Signed. Trees with arithmetic route through
        // eval() above (which tracks signedness); this arm fires for bare
        // Signed wrappers and Signed operands in wide trees past the cap.
        Expr::Signed(inner) => const_eval(inner),
        Expr::Un { op, e } => {
            if *op == UnOp::Abs {
                return fold(e);
            }
            let val = const_eval(e)?;
            match op {
                UnOp::BNot => Some(!val),
                UnOp::Neg => Some(val.wrapping_neg()),
                UnOp::Not => Some(u128::from(val == 0)),
                UnOp::Pos => Some(val),
                // Reductions stay rejected: the own arms read the operand
                // pattern as identity, which is not the kernel's reduction
                // result — consumers keep their dynamic/fallback paths.
                _ => None,
            }
        }
        Expr::Bin { op, l, r } => {
            if *op == BinOp::Pow {
                return super::const_pow::fold(l, r);
            }
            let lv = const_eval(l)?;
            let rv = const_eval(r)?;
            match op {
                BinOp::Add => Some(lv.wrapping_add(rv)),
                BinOp::Sub => Some(lv.wrapping_sub(rv)),
                BinOp::Mul => Some(lv.wrapping_mul(rv)),
                BinOp::BAnd => Some(lv & rv),
                BinOp::BOr => Some(lv | rv),
                BinOp::BXor => Some(lv ^ rv),
                BinOp::Eq | BinOp::EqStrict => Some(u128::from(lv == rv)),
                BinOp::Ne | BinOp::NeStrict => Some(u128::from(lv != rv)),
                BinOp::Lt => Some(u128::from(lv < rv)),
                BinOp::Le => Some(u128::from(lv <= rv)),
                BinOp::Gt => Some(u128::from(lv > rv)),
                BinOp::Ge => Some(u128::from(lv >= rv)),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod not_tests;
#[cfg(test)]
mod tests;
