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
fn folds_signed_left_add_sub_with_wider_unsigned_right() {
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
        Some(62)
    );
}

#[test]
fn rejects_ambiguous_wide_and_nonconstant_operands() {
    // abs(0 - 7) folds: Value::abs always reads two's complement signed.
    assert_eq!(fold(&bin(BinOp::Sub, lit(32, 0), lit(32, 7))), Some(7));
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
fn rejects_zero_runtime_and_wide_divrem() {
    for op in [BinOp::Div, BinOp::Mod, BinOp::Rem] {
        assert!(eval(&bin(op, lit(32, 6), lit(32, 0))).is_none());
        assert!(eval(&bin(op, signed(lit(32, 6)), lit(32, 0))).is_none());
        assert!(eval(&bin(op, lit(32, 6), signed(lit(32, 0)))).is_none());
        assert!(eval(&bin(op, signed(lit(32, 6)), signed(lit(32, 0)))).is_none());
        assert!(eval(&bin(op, signed(lit(32, 6)), Expr::Sig(0))).is_none());
        assert!(eval(&bin(op, Expr::Sig(0), signed(lit(32, 3)))).is_none());
        assert!(eval(&bin(op, signed(lit(65, 6)), signed(lit(65, 3)))).is_none());
    }
}

/// Reference for the signed forms, mirroring hdl-sim's `eval_bin_signed` /
/// `signed_muldiv` built on the kernel's public `Value` primitives: each side
/// extends to the result width per its own signedness, both read as
/// two's-complement i128, `rem` truncates toward zero and `mod` carries the
/// divisor's sign. `None` means a zero divisor (the kernel latches its math
/// fault and yields X — the fold must stay rejected there).
fn kernel_signed_divrem(
    op: BinOp,
    left: &Value,
    right: &Value,
    left_signed: bool,
    right_signed: bool,
) -> Option<u64> {
    let w = left.width().max(right.width()).max(1);
    let extend = |v: &Value, signed: bool| -> Option<Value> {
        if signed {
            Some(Value::from_i128(w, v.to_i128_signed(v.width())?))
        } else {
            Some(v.resize(w))
        }
    };
    let a = extend(left, left_signed)?.to_i128_signed(w)?;
    let b = extend(right, right_signed)?.to_i128_signed(w)?;
    if b == 0 {
        return None;
    }
    let r = match op {
        BinOp::Div => a.checked_div(b)?,
        BinOp::Rem => a.checked_rem(b)?,
        _ => {
            let rem = a.checked_rem(b)?;
            if rem != 0 && ((rem < 0) != (b < 0)) {
                rem + b
            } else {
                rem
            }
        }
    };
    Value::from_i128(w, r).to_u64()
}

fn check_signed_divrem(
    op: BinOp,
    left_width: usize,
    right_width: usize,
    a: u64,
    b: u64,
    left_signed: bool,
    right_signed: bool,
) {
    let left = Value::from_u64(left_width, a);
    let right = Value::from_u64(right_width, b);
    let wrap = |e: Expr, is_signed: bool| if is_signed { signed(e) } else { e };
    let expr = bin(
        op,
        wrap(Expr::Lit(left.clone()), left_signed),
        wrap(Expr::Lit(right.clone()), right_signed),
    );
    let folded = eval(&expr).map(|operand| operand.masked_value());
    let context = format!(
        "op={op:?} left_width={left_width} right_width={right_width} a={a} b={b} left_signed={left_signed} right_signed={right_signed}"
    );
    match kernel_signed_divrem(op, &left, &right, left_signed, right_signed) {
        Some(expected) => assert_eq!(folded, Some(u128::from(expected)), "{context}"),
        None => assert_eq!(folded, None, "zero divisor must stay rejected: {context}"),
    }
}

#[test]
fn folds_signed_divrem_like_interpreter() {
    let widths = [1, 4, 8, 32, 64];
    let values = [0, 1, 2, 3, 7, u64::MAX];
    for op in [BinOp::Div, BinOp::Mod, BinOp::Rem] {
        for left_width in widths {
            for right_width in widths {
                for a in values {
                    for b in values {
                        for (left_signed, right_signed) in
                            [(true, true), (true, false), (false, true)]
                        {
                            check_signed_divrem(
                                op,
                                left_width,
                                right_width,
                                a,
                                b,
                                left_signed,
                                right_signed,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn folds_signed_divrem_sign_semantics() {
    let s8 = |v: u64| signed(lit(8, v));
    let masked = |e: Expr| eval(&e).map(|operand| operand.masked_value());
    assert_eq!(masked(bin(BinOp::Div, s8(0xfa), s8(3))), Some(0xfe));
    assert_eq!(masked(bin(BinOp::Div, s8(6), s8(0xfd))), Some(0xfe));
    assert_eq!(masked(bin(BinOp::Div, s8(0xfa), s8(0xfd))), Some(2));
    assert_eq!(masked(bin(BinOp::Rem, s8(0xf9), s8(3))), Some(0xff));
    assert_eq!(masked(bin(BinOp::Rem, s8(7), s8(0xfd))), Some(1));
    assert_eq!(masked(bin(BinOp::Mod, s8(0xf9), s8(3))), Some(2));
    assert_eq!(masked(bin(BinOp::Mod, s8(7), s8(0xfd))), Some(0xfe));
    assert_eq!(masked(bin(BinOp::Mod, s8(0xf9), s8(0xfd))), Some(0xff));
    assert_eq!(
        masked(bin(BinOp::Div, signed(lit(4, 0xa)), signed(lit(8, 3)))),
        Some(0xfe)
    );
    assert_eq!(masked(bin(BinOp::Div, s8(0xfa), lit(8, 3))), Some(0xfe));
    assert_eq!(
        masked(bin(BinOp::Div, signed(lit(4, 6)), lit(4, 0xf))),
        Some(0xa)
    );
    assert!(eval(&bin(BinOp::Div, s8(6), s8(3))).is_some_and(|o| o.signed));
    assert!(!eval(&bin(BinOp::Div, s8(6), lit(8, 3))).is_some_and(|o| o.signed));
}

/// Reference for signed constant Mul, mirroring the kernel's `signed_muldiv`
/// Mul arm on the public `Value` primitives: result width L+R+1, each side
/// extended per its own signedness, wrapping i128 product, low `w` bits kept.
fn kernel_signed_mul(
    left: &Value,
    right: &Value,
    left_signed: bool,
    right_signed: bool,
) -> Option<u64> {
    let w = left
        .width()
        .saturating_add(right.width())
        .saturating_add(1)
        .max(1);
    let extend = |v: &Value, signed: bool| -> Option<Value> {
        if signed {
            Some(Value::from_i128(w, v.to_i128_signed(v.width())?))
        } else {
            Some(v.resize(w))
        }
    };
    let a = extend(left, left_signed)?.to_i128_signed(w)?;
    let b = extend(right, right_signed)?.to_i128_signed(w)?;
    Value::from_i128(w, a.wrapping_mul(b)).to_u64()
}

fn check_signed_mul(
    left_width: usize,
    right_width: usize,
    a: u64,
    b: u64,
    left_signed: bool,
    right_signed: bool,
) {
    let left = Value::from_u64(left_width, a);
    let right = Value::from_u64(right_width, b);
    let wrap = |e: Expr, is_signed: bool| if is_signed { signed(e) } else { e };
    let expr = bin(
        BinOp::Mul,
        wrap(Expr::Lit(left.clone()), left_signed),
        wrap(Expr::Lit(right.clone()), right_signed),
    );
    let folded = eval(&expr).map(|operand| operand.masked_value());
    let context = format!(
        "left_width={left_width} right_width={right_width} a={a} b={b} left_signed={left_signed} right_signed={right_signed}"
    );
    if left_width + right_width + 1 > 64 {
        assert_eq!(
            folded, None,
            "wide signed mul must stay rejected: {context}"
        );
        return;
    }
    let expected = kernel_signed_mul(&left, &right, left_signed, right_signed)
        .expect("known operands at width <= 64");
    assert_eq!(folded, Some(u128::from(expected)), "{context}");
}

#[test]
fn folds_signed_mul_like_interpreter() {
    let widths = [1, 4, 8, 32];
    let values = [0, 1, 2, 3, 7, u64::MAX];
    for left_width in widths {
        for right_width in widths {
            for a in values {
                for b in values {
                    for (left_signed, right_signed) in [(true, true), (true, false), (false, true)]
                    {
                        check_signed_mul(left_width, right_width, a, b, left_signed, right_signed);
                    }
                }
            }
        }
    }
}

#[test]
fn folds_signed_mul_semantics() {
    let masked = |e: Expr| eval(&e).map(|operand| operand.masked_value());
    assert_eq!(
        masked(bin(BinOp::Mul, signed(lit(8, 0xfe)), signed(lit(8, 2)))),
        Some(0x1fffc)
    );
    assert_eq!(
        masked(bin(BinOp::Mul, signed(lit(4, 0xe)), lit(4, 2))),
        Some(0x1fc)
    );
    assert_eq!(
        masked(bin(BinOp::Mul, signed(lit(4, 0xe)), signed(lit(4, 0xe)))),
        Some(4)
    );
    assert!(eval(&bin(BinOp::Mul, signed(lit(40, 3)), signed(lit(40, 2)))).is_none());
    assert!(eval(&bin(BinOp::Mul, signed(lit(8, 2)), signed(lit(8, 3)))).is_some_and(|o| o.signed));
    assert!(!eval(&bin(BinOp::Mul, signed(lit(8, 2)), lit(8, 3))).is_some_and(|o| o.signed));
}

/// Reference for signed constant Add/Sub, mirroring the kernel's
/// `eval_bin_signed` i128 arm on the public `Value` primitives: result width
/// is the wider operand, each side extends per its own signedness, and the
/// wrapping i128 sum keeps the low `w` bits.
fn kernel_signed_add_sub(
    op: BinOp,
    left: &Value,
    right: &Value,
    left_signed: bool,
    right_signed: bool,
) -> Option<u64> {
    let w = left.width().max(right.width()).max(1);
    let extend = |v: &Value, signed: bool| -> Option<Value> {
        if signed {
            Some(Value::from_i128(w, v.to_i128_signed(v.width())?))
        } else {
            Some(v.resize(w))
        }
    };
    let a = extend(left, left_signed)?.to_i128_signed(w)?;
    let b = extend(right, right_signed)?.to_i128_signed(w)?;
    let r = match op {
        BinOp::Add => a.wrapping_add(b),
        _ => a.wrapping_sub(b),
    };
    Value::from_i128(w, r).to_u64()
}

fn check_signed_add_sub(
    op: BinOp,
    left_width: usize,
    right_width: usize,
    a: u64,
    b: u64,
    left_signed: bool,
    right_signed: bool,
) {
    let left = Value::from_u64(left_width, a);
    let right = Value::from_u64(right_width, b);
    let wrap = |e: Expr, is_signed: bool| if is_signed { signed(e) } else { e };
    let expr = bin(
        op,
        wrap(Expr::Lit(left.clone()), left_signed),
        wrap(Expr::Lit(right.clone()), right_signed),
    );
    let folded = eval(&expr).map(|operand| operand.masked_value());
    let expected = kernel_signed_add_sub(op, &left, &right, left_signed, right_signed)
        .expect("known operands at width <= 64");
    assert_eq!(
        folded,
        Some(u128::from(expected)),
        "op={op:?} left_width={left_width} right_width={right_width} a={a} b={b} left_signed={left_signed} right_signed={right_signed}"
    );
}

#[test]
fn folds_signed_add_sub_like_interpreter() {
    let widths = [1, 4, 8, 32, 64];
    let values = [0, 1, 2, 3, 7, u64::MAX];
    for op in [BinOp::Add, BinOp::Sub] {
        for left_width in widths {
            for right_width in widths {
                for a in values {
                    for b in values {
                        for (left_signed, right_signed) in
                            [(true, true), (true, false), (false, true)]
                        {
                            check_signed_add_sub(
                                op,
                                left_width,
                                right_width,
                                a,
                                b,
                                left_signed,
                                right_signed,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn folds_signed_add_sub_mixed_width_semantics() {
    let masked = |e: Expr| eval(&e).map(|operand| operand.masked_value());
    assert_eq!(
        masked(bin(BinOp::Add, lit(6, 1), signed(lit(4, 0xf)))),
        Some(0)
    );
    assert_eq!(
        masked(bin(BinOp::Sub, lit(6, 1), signed(lit(4, 0xf)))),
        Some(2)
    );
    assert_eq!(
        masked(bin(BinOp::Add, signed(lit(6, 2)), signed(lit(4, 0xf)))),
        Some(1)
    );
    assert_eq!(
        masked(bin(BinOp::Sub, signed(lit(6, 2)), signed(lit(4, 0xf)))),
        Some(3)
    );
    assert_eq!(
        masked(bin(BinOp::Add, signed(lit(4, 0xf)), signed(lit(4, 0xf)))),
        Some(0xe)
    );
    assert!(eval(&bin(BinOp::Add, signed(lit(8, 2)), signed(lit(8, 3)))).is_some_and(|o| o.signed));
    assert!(!eval(&bin(BinOp::Add, signed(lit(8, 2)), lit(8, 3))).is_some_and(|o| o.signed));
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
fn const_eval_routes_divrem_trees_through_the_exact_folder() {
    let div = bin(BinOp::Div, lit(4, 6), lit(4, 3));
    assert_eq!(super::super::expr::const_eval(&div), Some(2));
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Add, div.clone(), lit(4, 1))),
        Some(3)
    );
    // masked at the expression width like the kernel, not unmasked
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Add, div, lit(4, 15))),
        Some(1)
    );
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Mod, lit(4, 7), lit(4, 4))),
        Some(3)
    );
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Rem, lit(4, 7), lit(4, 4))),
        Some(3)
    );
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Div, lit(4, 6), lit(4, 0))),
        None
    );
}

#[test]
fn const_eval_masks_unsigned_arithmetic_like_the_kernel() {
    // overflowing add wraps at the expression width
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Add, lit(4, 15), lit(4, 2))),
        Some(1)
    );
    // Neg and BNot mask at the operand width
    assert_eq!(
        super::super::expr::const_eval(&un(UnOp::Neg, lit(4, 3))),
        Some(13)
    );
    assert_eq!(
        super::super::expr::const_eval(&un(UnOp::BNot, lit(4, 0))),
        Some(15)
    );
    // mixed-width bitwise: the folder rejects (kernel X-extends), so
    // const_eval is None and consumers keep their fallback paths
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::BOr, lit(4, 1), lit(8, 2))),
        None
    );
    // non-arithmetic trees keep the own arms
    assert_eq!(
        super::super::expr::const_eval(&bin(
            BinOp::Eq,
            bin(BinOp::Add, lit(4, 1), lit(4, 2)),
            lit(4, 3)
        )),
        Some(1)
    );
    // signed trees route through the folder (each operand extends per its
    // own signedness: $signed(4'hf) sign-extends to 6 bits, so 63 - 1 = 62)
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Sub, signed(lit(4, 0xf)), lit(6, 1))),
        Some(62)
    );
    // plain non-overflowing arithmetic is unchanged
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Add, lit(4, 2), lit(4, 3))),
        Some(5)
    );
    // trees widening past the folder's 64-bit cap keep the own arms
    // (VHDL integer Mul widens 32+32 to 65 bits)
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Mul, lit(32, 3), lit(32, 2))),
        Some(6)
    );
}

#[test]
fn const_eval_routes_signed_trees_through_the_folder() {
    // signed Mul widens to L+R+1 and keeps the low bits (-1 * 2 = 30 at 5)
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Mul, signed(lit(2, 3)), lit(2, 2))),
        Some(30)
    );
    // equal-width signed bitwise folds; mixed-width stays rejected
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::BAnd, signed(lit(4, 0xf)), lit(4, 3))),
        Some(3)
    );
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::BAnd, signed(lit(4, 0xf)), lit(6, 3))),
        None
    );
    // signed trees past the 64-bit cap keep the own arms (None at Signed)
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Add, signed(lit(65, 1)), signed(lit(65, 1)))),
        None
    );
    // a bare Signed without arithmetic keeps the own arms
    assert_eq!(super::super::expr::const_eval(&signed(lit(4, 0xf))), None);
    // compares are folder nodes now: $signed(4'hf) < 6'd1 folds to 1 (-1 < 1)
    assert_eq!(
        super::super::expr::const_eval(&bin(BinOp::Lt, signed(lit(4, 0xf)), lit(6, 1))),
        Some(1)
    );
}

#[test]
fn nested_abs_of_unsigned_sub_folds() {
    // abs(0 - 7) with 8-bit literals reads as −7 signed, so abs yields 7.
    let e = bin(
        BinOp::Add,
        lit(32, 1),
        un(UnOp::Abs, bin(BinOp::Sub, lit(8, 0), lit(8, 7))),
    );
    assert!(super::super::check::check_const_expr(&e).is_ok());
}

#[test]
fn const_eval_folds_compare_and_reduction_trees() {
    let ce = |e: &Expr| super::super::expr::const_eval(e);
    let lt = bin(BinOp::Lt, bin(BinOp::Add, lit(4, 15), lit(4, 2)), lit(4, 3));
    let slt = bin(BinOp::Lt, signed(lit(4, 0xf)), signed(lit(4, 1)));
    let red = un(UnOp::RedOr, lit(4, 0xa));
    assert_eq!(ce(&bin(BinOp::Add, lt, lit(4, 15))), Some(0));
    assert_eq!(ce(&slt), Some(1));
    assert_eq!(ce(&bin(BinOp::Add, slt, lit(4, 0))), Some(15));
    assert_eq!(ce(&bin(BinOp::Eq, lit(4, 0xf), lit(8, 0x0f))), Some(1));
    assert_eq!(ce(&un(UnOp::RedAnd, lit(4, 0xa))), Some(0));
    assert_eq!(ce(&bin(BinOp::Add, red, lit(4, 15))), Some(0));
    assert_eq!(ce(&bin(BinOp::Lt, lit(65, 1), lit(65, 2))), None);
}
