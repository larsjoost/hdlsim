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
fn not_folds_to_one_bit_with_passed_through_signed_flag() {
    let r = eval(&un(UnOp::Not, lit(4, 0))).unwrap();
    assert_eq!((r.value, r.width, r.signed), (1, 1, false));
    let r = eval(&un(UnOp::Not, lit(4, 5))).unwrap();
    assert_eq!((r.value, r.width, r.signed), (0, 1, false));
    let r = eval(&un(UnOp::Not, signed(lit(4, 0)))).unwrap();
    assert_eq!((r.value, r.width, r.signed), (1, 1, true));
}

#[test]
fn not_trees_route_wholly_through_the_folder() {
    // the masked 4-bit sum is zero, so the kernel's logical not is 1
    let tree = un(UnOp::Not, bin(BinOp::Add, lit(4, 15), lit(4, 1)));
    assert_eq!(const_eval(&tree), Some(1));
    // not of a reduction folds through the folder too
    let tree = un(UnOp::Not, un(UnOp::RedAnd, lit(4, 0b1010)));
    assert_eq!(const_eval(&tree), Some(1));
    // a signed not result sign-extends inside a signed parent
    let tree = bin(
        BinOp::Add,
        signed(un(UnOp::Not, signed(lit(4, 0)))),
        lit(4, 0),
    );
    assert_eq!(const_eval(&tree), Some(15));
    // wide operands: the folder caps at 64 bits and rejects, so
    // const_eval returns None and the consumer keeps its fallback
    let wide = un(UnOp::Not, bin(BinOp::Add, lit(65, 7), lit(65, 1)));
    assert_eq!(width_upper_bound(&wide), 1);
    assert_eq!(const_eval(&wide), None);
}
