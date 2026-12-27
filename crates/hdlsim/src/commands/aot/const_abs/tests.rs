use super::*;
use hdl_ir::Value;

fn lit(width: usize, value: u64) -> Expr {
    Expr::Lit(Value::from_u64(width, value))
}

fn signed(e: Expr) -> Expr {
    Expr::Signed(Box::new(e))
}

fn un(op: UnOp, e: Expr) -> Expr {
    Expr::Un { op, e: Box::new(e) }
}

fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::Bin {
        op,
        l: Box::new(l),
        r: Box::new(r),
    }
}

#[test]
fn folds_exact_literals_and_composites() {
    assert_eq!(fold(&lit(32, 7)), Some(7));
    assert_eq!(fold(&lit(8, 0xfe)), Some(2));
    assert_eq!(fold(&signed(lit(32, 0xffff_fff9))), Some(7));
    assert_eq!(fold(&signed(lit(8, 0x80))), Some(128));
    assert_eq!(fold(&signed(lit(1, 1))), Some(1));
    assert_eq!(fold(&bin(BinOp::Add, lit(32, 2), lit(32, 3))), Some(5));
    assert_eq!(
        fold(&bin(BinOp::Mul, lit(8, 0x10), lit(8, 0x10))),
        Some(256)
    );
    assert_eq!(
        fold(&bin(BinOp::Sub, signed(lit(8, 0)), signed(lit(8, 7)),)),
        Some(7)
    );
    assert_eq!(fold(&un(UnOp::Abs, signed(lit(32, 0xffff_fff9)))), Some(7));
    assert_eq!(fold(&bin(BinOp::Pow, lit(32, 2), lit(32, 3))), Some(8));
}

#[test]
fn folds_signed_left_addition_with_wider_unsigned_right() {
    let plus_zero = bin(BinOp::Add, signed(lit(4, 0xf)), lit(6, 0));
    let plus_one = bin(BinOp::Add, signed(lit(4, 0xf)), lit(6, 1));
    assert_eq!(
        eval(&plus_zero).map(|operand| operand.masked_value()),
        Some(63)
    );
    assert_eq!(
        eval(&plus_one).map(|operand| operand.masked_value()),
        Some(0)
    );
    assert_eq!(
        eval(&bin(BinOp::Sub, signed(lit(4, 0xf)), lit(6, 1)))
            .map(|operand| operand.masked_value()),
        None
    );
}

#[test]
fn rejects_ambiguous_wide_and_nonconstant_operands() {
    assert_eq!(fold(&bin(BinOp::Sub, lit(32, 0), lit(32, 7))), None);
    assert_eq!(fold(&signed(lit(65, 1))), None);
    assert_eq!(fold(&Expr::Sig(0)), None);
    assert_eq!(fold(&bin(BinOp::BOr, lit(8, 1), lit(16, 2))), None);
}

fn check_divrem(op: BinOp, left_width: usize, right_width: usize, a: u64, b: u64) {
    let left = Value::from_u64(left_width, a);
    let right = Value::from_u64(right_width, b);
    if right.to_u64() == Some(0) {
        return;
    }
    let expected = left
        .binop(op, &right)
        .to_u64()
        .expect("known operands with a nonzero divisor");
    let expr = bin(op, Expr::Lit(left), Expr::Lit(right));
    assert_eq!(
        eval(&expr).map(|operand| operand.masked_value()),
        Some(u128::from(expected)),
        "op={op:?} left_width={left_width} right_width={right_width} a={a} b={b}"
    );
}

#[test]
fn folds_unsigned_divrem_like_interpreter() {
    let widths = [1, 4, 8, 32, 64];
    let values = [0, 1, 2, 3, 7, u64::MAX];
    for op in [BinOp::Div, BinOp::Mod, BinOp::Rem] {
        for left_width in widths {
            for right_width in widths {
                for a in values {
                    for b in values {
                        check_divrem(op, left_width, right_width, a, b);
                    }
                }
            }
        }
    }
}

#[test]
fn rejects_signed_and_zero_divrem() {
    for op in [BinOp::Div, BinOp::Mod, BinOp::Rem] {
        assert!(eval(&bin(op, lit(32, 6), lit(32, 0))).is_none());
        assert!(eval(&bin(op, signed(lit(32, 6)), lit(32, 3))).is_none());
        assert!(eval(&bin(op, lit(32, 6), signed(lit(32, 3)))).is_none());
    }
}

#[test]
fn rejects_real_and_unknown_literals() {
    assert_eq!(fold(&Expr::Lit(Value::from_f64(-2.5))), None);
    assert_eq!(fold(&Expr::Lit(Value::x(8))), None);
}

#[test]
fn const_eval_uses_the_exact_folder() {
    let e = un(UnOp::Abs, signed(lit(32, 0xffff_fff9)));
    assert_eq!(super::super::expr::const_eval(&e), Some(7));
}

#[test]
fn const_eval_accepts_exact_nested_abs() {
    let e = bin(BinOp::Add, lit(32, 1), un(UnOp::Abs, signed(lit(8, 0xfe))));
    assert_eq!(super::super::expr::const_eval(&e), Some(3));
    assert!(super::super::check::check_const_expr(&e).is_ok());
}

#[test]
fn nested_inexact_abs_remains_rejected() {
    let e = bin(
        BinOp::Add,
        lit(32, 1),
        un(UnOp::Abs, bin(BinOp::Sub, lit(8, 0), lit(8, 7))),
    );
    assert!(super::super::check::check_const_expr(&e).is_err());
}
