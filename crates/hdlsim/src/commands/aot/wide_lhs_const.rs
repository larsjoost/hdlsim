use super::lhs::lhs_sig_ids;
use hdl_ir::elab::Flat;
use hdl_ir::value::UnOp;
use hdl_ir::{Expr, SigId, Stmt, Value};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Constant {
    value: u128,
    width: usize,
}

type Constants = HashMap<SigId, Constant>;

pub(super) fn normalize_flat(flat: &mut Flat) -> bool {
    let source = flat.clone();
    let mut changed = false;
    for proc in &mut flat.procs {
        let mut constants = Constants::new();
        changed |= fold_stmt(&source, &mut proc.body, &mut constants);
    }
    changed
}

fn fold_stmt(flat: &Flat, stmt: &mut Stmt, constants: &mut Constants) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => fold_stmt(flat, inner, constants),
        Stmt::Block(stmts) => {
            let mut changed = false;
            for stmt in stmts {
                changed |= fold_stmt(flat, stmt, constants);
            }
            changed
        }
        Stmt::Assign { lhs, rhs, nba } => {
            let changed = fold_lhs(flat, lhs, constants);
            update_constants(flat, lhs, rhs, *nba, constants);
            changed
        }
        _ => {
            constants.clear();
            false
        }
    }
}

fn update_constants(flat: &Flat, lhs: &Expr, rhs: &Expr, nba: bool, constants: &mut Constants) {
    let mut written = Vec::new();
    lhs_sig_ids(lhs, &mut written);
    for sid in written {
        constants.remove(&sid);
    }
    if nba {
        return;
    }
    let Expr::Sig(sid) = lhs else {
        return;
    };
    let Some(target_width) = flat.signals.get(*sid as usize).map(|sig| sig.width) else {
        return;
    };
    if let Some(constant) = assignment_constant(rhs, target_width) {
        constants.insert(*sid, constant);
    }
}

fn literal_constant(e: &Expr) -> Option<Constant> {
    match e {
        Expr::Lit(value) if value.is_known() && !value.real => Some(Constant {
            value: super::codegen::value_to_u128(value),
            width: value.width(),
        }),
        Expr::Signed(inner) => literal_constant(inner),
        _ => None,
    }
}

fn mask(width: usize) -> u128 {
    if width == 128 {
        u128::MAX
    } else {
        (1u128 << width) - 1
    }
}

fn resized_constant(inner: Constant, width: usize, signed: bool) -> Option<Constant> {
    if inner.width == 0 || inner.width > 128 || width == 0 || width > 128 {
        return None;
    }
    let value = inner.value & mask(inner.width);
    let value = if width < inner.width {
        value & mask(width)
    } else if signed && inner.width < width && value & (1u128 << (inner.width - 1)) != 0 {
        value | (mask(width) ^ mask(inner.width))
    } else {
        value
    };
    Some(Constant { value, width })
}

fn assignment_constant(e: &Expr, target_width: usize) -> Option<Constant> {
    if let Expr::Resize { e, width, signed } = e {
        if *width <= 64 || *width > 128 || *width != target_width {
            return None;
        }
        return resized_constant(literal_constant(e)?, *width, *signed);
    }
    let constant = literal_constant(e)?;
    (constant.width > 64 && constant.width == target_width).then_some(constant)
}

fn kernel_abs(constant: Constant) -> u64 {
    let value = constant.value as u64;
    let signed =
        if constant.width > 0 && constant.width < 64 && (value >> (constant.width - 1)) & 1 == 1 {
            (value | (u64::MAX << constant.width)) as i64
        } else {
            value as i64
        };
    signed.unsigned_abs()
}

fn fold_offset(flat: &Flat, e: &mut Expr, constants: &Constants) -> bool {
    let wide = super::expr::expr_width(flat, e) > 64;
    let replacement = match e {
        Expr::Un {
            op: UnOp::Abs,
            e: inner,
        } if wide => {
            let Expr::Sig(sid) = inner.as_ref() else {
                return false;
            };
            constants
                .get(sid)
                .map(|constant| Value::from_u64(constant.width, kernel_abs(*constant)))
        }
        _ => None,
    };
    if let Some(value) = replacement {
        *e = Expr::Lit(value);
        true
    } else {
        false
    }
}

fn fold_lhs(flat: &Flat, e: &mut Expr, constants: &Constants) -> bool {
    match e {
        Expr::Idx { e, i } => {
            let base = fold_lhs(flat, e, constants);
            let index = fold_offset(flat, i, constants);
            base | index
        }
        Expr::Sel { e, msb, lsb } => {
            let base = fold_lhs(flat, e, constants);
            let high = fold_offset(flat, msb, constants);
            let low = fold_offset(flat, lsb, constants);
            base | high | low
        }
        Expr::Concat(parts) => {
            let mut changed = false;
            for part in parts {
                changed |= fold_lhs(flat, part, constants);
            }
            changed
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{assignment_constant, kernel_abs, Constant};
    use hdl_ir::{Expr, Value};

    fn literal(width: usize, value: u64) -> Expr {
        Expr::Lit(Value::from_u64(width, value))
    }

    #[test]
    fn signed_resize_preserves_low64_abs() {
        let expr = Expr::Resize {
            e: Box::new(Expr::Signed(Box::new(literal(32, 0xfffffffe)))),
            width: 65,
            signed: true,
        };
        let constant = assignment_constant(&expr, 65).expect("literal resize folds");
        assert_eq!(constant.width, 65);
        assert_eq!(kernel_abs(constant), 2);
    }

    #[test]
    fn unsigned_resize_zero_extends() {
        let expr = Expr::Resize {
            e: Box::new(Expr::Signed(Box::new(literal(32, 0xfffffffe)))),
            width: 65,
            signed: false,
        };
        let constant = assignment_constant(&expr, 65).expect("literal resize folds");
        assert_eq!(constant.value, 0xfffffffe);
        assert_eq!(kernel_abs(constant), 0xfffffffe);
    }

    #[test]
    fn kernel_abs_uses_only_low64() {
        let high = Constant {
            value: (1u128 << 64) | 3,
            width: 65,
        };
        assert_eq!(kernel_abs(high), 3);
        let minimum = Constant {
            value: 1u128 << 63,
            width: 65,
        };
        assert_eq!(kernel_abs(minimum), 1u64 << 63);
    }
}
