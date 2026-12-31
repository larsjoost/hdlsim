use super::*;
use hdl_ir::value::UnOp;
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

fn pow(l: Expr, r: Expr) -> Expr {
    bin(BinOp::Pow, l, r)
}

#[test]
fn matches_interpreter_modular_exponentiation() {
    let widths = [1, 2, 8, 32, 63, 64];
    let bases = [0, 1, 2, 3, 0x8000_0000_0000_0000, u64::MAX];
    let exponents = [0, 1, 2, 3, 7, 8, 31, 32, 63, 64, 127, u64::MAX];
    for left_width in widths {
        for right_width in widths {
            for base in bases {
                for exponent in exponents {
                    let left = Value::from_u64(left_width, base);
                    let right = Value::from_u64(right_width, exponent);
                    let expected = left
                        .binop(BinOp::Pow, &right)
                        .to_u64()
                        .expect("known integer operands");
                    assert_eq!(
                        fold(&Expr::Lit(left), &Expr::Lit(right)),
                        Some(u128::from(expected)),
                        "left_width={left_width} right_width={right_width} base={base} exponent={exponent}"
                    );
                }
            }
        }
    }
}

#[test]
fn matches_interpreter_signed_modular_exponentiation() {
    // Kernel reference: `eval_bin_signed` extends each side to the result
    // width per its own signedness, then evaluates `l2.binop(Pow, r2)` —
    // the u64 readings of those extended patterns (a negative exponent
    // reads as its sign-extended pattern).
    let widths = [1, 4, 8, 32];
    let values = [0, 1, 2, 3, 7, u64::MAX];
    for left_width in widths {
        for right_width in widths {
            for base in values {
                for exponent in values {
                    for (left_signed, right_signed) in
                        [(true, true), (true, false), (false, true), (false, false)]
                    {
                        let left = Value::from_u64(left_width, base);
                        let right = Value::from_u64(right_width, exponent);
                        let w = left_width.max(right_width).max(1);
                        let extend = |v: &Value, signed: bool| {
                            if signed {
                                Value::from_i128(w, v.to_i128_signed(v.width()).expect("known"))
                            } else {
                                v.resize(w)
                            }
                        };
                        let l2 = extend(&left, left_signed);
                        let r2 = extend(&right, right_signed);
                        let expected = l2
                            .binop(BinOp::Pow, &r2)
                            .to_u64()
                            .expect("known integer operands");
                        let wrap = |e: Expr, signed: bool| {
                            if signed {
                                self::signed(e)
                            } else {
                                e
                            }
                        };
                        assert_eq!(
                            fold(
                                &wrap(Expr::Lit(left.clone()), left_signed),
                                &wrap(Expr::Lit(right.clone()), right_signed),
                            ),
                            Some(u128::from(expected)),
                            "left_width={left_width} right_width={right_width} base={base} exponent={exponent} left_signed={left_signed} right_signed={right_signed}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn folds_exact_composite_operands() {
    assert_eq!(fold(&lit(32, 0), &lit(32, 0)), Some(1));
    assert_eq!(
        fold(&lit(32, 2), &bin(BinOp::Add, lit(32, 1), lit(32, 2)),),
        Some(8)
    );
    assert_eq!(
        fold(&bin(BinOp::Add, lit(32, 1), lit(32, 1)), &lit(32, 3),),
        Some(8)
    );
    assert_eq!(
        fold(&un(UnOp::Abs, signed(lit(32, 0xffff_fffe))), &lit(32, 3),),
        Some(8)
    );
    assert_eq!(
        fold(&signed(lit(32, 0xffff_fffe)), &lit(32, 3)),
        Some(0xffff_fff8)
    );
    assert_eq!(fold(&lit(8, 2), &lit(32, 3)), Some(8));
    assert_eq!(fold(&lit(64, 2), &lit(8, 63)), Some(0x8000_0000_0000_0000));
    assert_eq!(fold(&pow(lit(32, 2), lit(32, 3)), &lit(32, 2)), Some(64));
}

#[test]
fn folds_signed_pow_operands_at_mixed_widths() {
    assert_eq!(fold(&signed(lit(4, 0xf)), &lit(6, 2)), Some(1));
    assert_eq!(fold(&signed(lit(4, 0xf)), &lit(6, 3)), Some(63));
    assert_eq!(fold(&signed(lit(4, 8)), &lit(6, 2)), Some(0));
    assert_eq!(
        fold(&bin(BinOp::Add, signed(lit(4, 0xf)), lit(6, 0)), &lit(6, 1)),
        Some(63)
    );
    assert_eq!(
        fold(&bin(BinOp::Add, signed(lit(4, 0xf)), lit(6, 1)), &lit(6, 1)),
        Some(0)
    );
    assert_eq!(fold(&signed(lit(4, 2)), &signed(lit(6, 3))), Some(8));
    assert_eq!(fold(&lit(4, 0xf), &signed(lit(6, 2))), Some(33));
}

#[test]
fn folds_unsigned_divrem_exponents() {
    assert_eq!(
        fold(&lit(4, 2), &bin(BinOp::Div, lit(4, 6), lit(4, 3))),
        Some(4)
    );
    assert_eq!(
        fold(&lit(4, 2), &bin(BinOp::Mod, lit(4, 7), lit(4, 4))),
        Some(8)
    );
    assert_eq!(
        fold(&lit(4, 2), &bin(BinOp::Rem, lit(4, 7), lit(4, 4))),
        Some(8)
    );
}

#[test]
fn folds_signed_mul_operands() {
    assert_eq!(
        fold(
            &bin(BinOp::Mul, signed(lit(8, 0xfe)), signed(lit(8, 2))),
            &lit(17, 1),
        ),
        Some(0x1fffc)
    );
    assert_eq!(
        fold(
            &bin(BinOp::Mul, signed(lit(8, 0xfe)), signed(lit(8, 2))),
            &lit(4, 1),
        ),
        Some(0x1fffc)
    );
}

#[test]
fn folds_wide_composite_operands() {
    assert_eq!(fold(&lit(65, 2), &lit(65, 3)), Some(8));
    assert_eq!(fold(&signed(lit(65, 2)), &lit(4, 3)), Some(8));
    assert_eq!(
        fold(&lit(4, 2), &bin(BinOp::Div, signed(lit(65, 6)), lit(4, 3)),),
        Some(4)
    );
    assert_eq!(
        fold(
            &lit(4, 2),
            &bin(BinOp::Mul, signed(lit(40, 3)), signed(lit(40, 2))),
        ),
        Some(64)
    );
    assert_eq!(
        fold(
            &lit(4, 2),
            &bin(BinOp::Add, signed(lit(65, 1)), signed(lit(65, 1))),
        ),
        Some(4)
    );
    assert_eq!(fold(&lit(128, 2), &lit(128, 127)), Some(1u128 << 127));
    assert_eq!(fold(&lit(128, 2), &lit(128, 128)), Some(0));
}

#[test]
fn rejects_oversize_and_nonconstant_operands() {
    assert_eq!(fold(&lit(129, 2), &lit(4, 3)), None);
    assert_eq!(fold(&lit(32, 2), &Expr::Sig(0)), None);
    assert_eq!(
        fold(&bin(BinOp::BOr, lit(8, 1), lit(16, 2)), &lit(32, 3),),
        None
    );
    assert_eq!(fold(&Expr::Lit(Value::from_f64(2.0)), &lit(32, 3)), None);
    assert_eq!(fold(&Expr::Lit(Value::x(32)), &lit(32, 3)), None);
}

#[test]
fn const_eval_folds_nested_pow_with_operand_width() {
    let root = pow(lit(32, 2), lit(32, 3));
    assert_eq!(super::super::expr::const_eval(&root), Some(8));
    let nested = bin(BinOp::Add, lit(32, 1), root.clone());
    assert_eq!(super::super::expr::const_eval(&nested), Some(9));
    let unary = un(UnOp::Neg, root);
    assert_eq!(super::super::expr::const_eval(&unary), Some(0xffff_fff8));
    let wrapped = bin(BinOp::Add, lit(4, 15), pow(lit(4, 2), lit(4, 3)));
    assert_eq!(super::super::expr::const_eval(&wrapped), Some(7));
    assert!(super::super::check::check_const_expr(&wrapped).is_ok());
}
