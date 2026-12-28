use super::*;

fn op(value: u128, width: usize, signed: bool) -> Operand {
    Operand {
        value,
        width,
        signed,
    }
}

#[test]
fn sar_masks_the_amount_mod_64() {
    // 8'h80 >>> 64 is the identity (amount mod 64 = 0)
    let r = eval_shift(BinOp::Sar, op(0x80, 8, false), op(64, 7, false)).unwrap();
    assert_eq!((r.value, r.width), (0x80, 8));
    // >>> 65 shifts by 1 with sign fill from the top bit
    let r = eval_shift(BinOp::Sar, op(0x80, 8, false), op(65, 7, false)).unwrap();
    assert_eq!(r.value, 0xc0);
    // the amount truncates to u32 before the mod: 2^32 + 1 reads as 1
    let r = eval_shift(BinOp::Sar, op(0x80, 8, false), op(0x1_0000_0001, 33, false)).unwrap();
    assert_eq!(r.value, 0xc0);
}

#[test]
fn shl_shr_fill_zero_for_large_amounts() {
    assert_eq!(
        eval_shift(BinOp::Shl, op(1, 8, false), op(64, 7, false))
            .unwrap()
            .value,
        0
    );
    assert_eq!(
        eval_shift(BinOp::Shr, op(0x80, 8, false), op(64, 7, false))
            .unwrap()
            .value,
        0
    );
    // amounts below 64 but at or above the width still fill zero
    assert_eq!(
        eval_shift(BinOp::Shl, op(1, 8, false), op(8, 7, false))
            .unwrap()
            .value,
        0
    );
    assert_eq!(
        eval_shift(BinOp::Shr, op(0x80, 8, false), op(8, 7, false))
            .unwrap()
            .value,
        0
    );
}

#[test]
fn signed_path_extends_the_amount_per_its_own_signedness() {
    // a signed amount sign-extends to the left width: 4'b1111 -> 16'hffff,
    // which is >= 64, so the shift fills zero
    let r = eval_shift(BinOp::Shl, op(1, 16, false), op(0xf, 4, true)).unwrap();
    assert_eq!(r.value, 0);
    // an unsigned amount on the signed path resizes (truncates) to the left
    // width: 33'd4294967297 keeps its low 8 bits = 1
    let r = eval_shift(BinOp::Shl, op(1, 8, true), op(0x1_0000_0001, 33, false)).unwrap();
    assert_eq!(r.value, 2);
    // the same amount on the unsigned path reads in full (>= 64 -> 0)
    let r = eval_shift(BinOp::Shl, op(1, 8, false), op(0x1_0000_0001, 33, false)).unwrap();
    assert_eq!(r.value, 0);
    // a signed amount wider than the left width keeps its full reading
    // (sign_extend never narrows): 8'hff = 255 >= 64 -> 0
    let r = eval_shift(BinOp::Shl, op(1, 4, false), op(0xff, 8, true)).unwrap();
    assert_eq!(r.value, 0);
}

#[test]
fn rotates_reduce_the_amount_mod_the_width() {
    // 4'b1001 rol 5 = rol 1 = 4'b0011; ror 5 = ror 1 = 4'b1100
    let r = eval_shift(BinOp::Rol, op(0b1001, 4, false), op(5, 4, false)).unwrap();
    assert_eq!(r.value, 0b0011);
    let r = eval_shift(BinOp::Ror, op(0b1001, 4, false), op(5, 4, false)).unwrap();
    assert_eq!(r.value, 0b1100);
    // 64-bit rotates reduce the amount mod 64
    let r = eval_shift(BinOp::Rol, op(1, 64, false), op(65, 7, false)).unwrap();
    assert_eq!(r.value, 2);
    // the amount truncates to u32 before the mod
    let r = eval_shift(
        BinOp::Rol,
        op(0b1001, 4, false),
        op(0x1_0000_0005, 33, false),
    )
    .unwrap();
    assert_eq!(r.value, 0b0011);
}

#[test]
fn result_keeps_the_left_width_and_signed_flag() {
    let r = eval_shift(BinOp::Shl, op(1, 8, true), op(1, 4, false)).unwrap();
    assert!(r.signed);
    assert_eq!((r.value, r.width), (2, 8));
    let r = eval_shift(BinOp::Shr, op(0x80, 8, false), op(3, 4, true)).unwrap();
    assert!(!r.signed);
    assert_eq!((r.value, r.width), (0x10, 8));
    // widths over 64 bits stay rejected
    assert!(eval_shift(BinOp::Shl, op(1, 65, false), op(1, 4, false)).is_none());
}
