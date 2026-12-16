//! `Value` tests: JSON/fmt rendering pinned outputs, packing round-trips,
//! and the inline/heap equivalence of the packed representation.

use super::ops::{and1, nand1, nor1, or1, xnor1, xor1};
use super::*;

#[test]
fn json_hex_for_clean_values_msb_first() {
    assert_eq!(
        serde_json::to_string(&Value::from_u64(8, 0xA5)).unwrap(),
        r#"{"w":8,"hex":"a5"}"#
    );
    assert_eq!(
        serde_json::to_string(&Value::from_u64(12, 0xABC)).unwrap(),
        r#"{"w":12,"hex":"abc"}"#
    );
    // Width not a multiple of 4: the top digit holds the leftover bits.
    assert_eq!(
        serde_json::to_string(&Value::from_u64(6, 0b11_1111)).unwrap(),
        r#"{"w":6,"hex":"f3"}"#
    );
    assert_eq!(
        serde_json::to_string(&Value::from_bits(vec![V1])).unwrap(),
        r#"{"w":1,"hex":"1"}"#
    );
}

#[test]
fn json_bits_string_for_x_z_and_metavalues() {
    // LSB-first [1,0,x,z] reads MSB-first as "zx01".
    let v = Value::from_bits(vec![V1, V0, VX, VZ]);
    assert_eq!(
        serde_json::to_string(&v).unwrap(),
        r#"{"w":4,"bits":"zx01"}"#
    );
    // Weak and metavalue states keep their own letters — no aliasing to
    // strong 0/1 (W must not look low, U must not look like a zero init).
    let v = Value::from_bits(vec![VW, VL, VH, VDASH, VU, V0, V1, VZ]);
    assert_eq!(
        serde_json::to_string(&v).unwrap(),
        r#"{"w":8,"bits":"z10u-hlw"}"#
    );
    assert_eq!(
        serde_json::to_string(&Value::from_bits(vec![VZ])).unwrap(),
        r#"{"w":1,"bits":"z"}"#
    );
}

#[test]
fn fmt_value_binary_hex_real_and_meta() {
    // Narrow clean values read as binary (bit positions visible).
    assert_eq!(Value::from_u64(4, 0b0001).fmt_value(), "0b0001");
    assert_eq!(Value::from_u64(8, 0).fmt_value(), "0b00000000");
    // Wider clean values read as hex; leading zero nibbles collapse.
    assert_eq!(Value::from_u64(16, 0x00ff).fmt_value(), "0xff");
    assert_eq!(Value::from_u64(16, 0x1000).fmt_value(), "0x1000");
    assert_eq!(Value::from_u64(12, 0xf).fmt_value(), "0xf");
    assert_eq!(Value::from_u64(10, 0b11_1111).fmt_value(), "0xf3");
    assert_eq!(Value::from_u64(12, 0).fmt_value(), "0x0");
    // Real-typed values decode the f64.
    let r = Value::from_f64(0.0);
    assert_eq!(r.fmt_value(), "r=0");
    let one = Value::from_f64(1.5);
    assert_eq!(one.fmt_value(), "r=1.5");
    // Metavalues print one state letter per bit, MSB first, quoted.
    let m = Value::from_bits(vec![V1, V0, VX, VZ]);
    assert_eq!(m.fmt_value(), r#""zx01""#);
}

#[test]
fn has_meta_distinguishes_clean_from_unknown() {
    assert!(!Value::from_u64(4, 0b1010).has_meta());
    assert!(Value::from_bits(vec![V0, VW, V1]).has_meta());
    assert!(!Value::from_u64(1, 0).has_meta());
}

#[test]
fn from_u64_roundtrip() {
    let v = Value::from_u64(8, 0xA5);
    assert_eq!(v.to_u64(), Some(0xA5));
    assert_eq!(v.bit(0), V1);
    assert_eq!(v.bit(1), V0);
    assert_eq!(v.bit(7), V1);
}

#[test]
fn to_i64_sign_extends_from_width() {
    // A width-32 integer holding -1 must read as -1, not 4294967295:
    // range-bound arithmetic (`0 to N-1` with N=0) depends on it.
    assert_eq!(Value::from_u64(32, u32::MAX as u64).to_i64(), Some(-1));
    assert_eq!(Value::from_u64(32, 5).to_i64(), Some(5));
    assert_eq!(Value::from_u64(8, 0xFF).to_i64(), Some(-1));
    assert_eq!(Value::from_u64(64, u64::MAX).to_i64(), Some(-1));
    assert_eq!(Value::x(4).to_i64(), None);
}

#[test]
fn to_i128_signed_extends_at_w() {
    // The kernel's signed comparisons sign-extend at the comparison
    // width, not the value's own width.
    assert_eq!(Value::from_u64(8, 0xFF).to_i128_signed(8), Some(-1));
    assert_eq!(Value::from_u64(8, 0xFF).to_i128_signed(16), Some(255));
    assert_eq!(Value::from_u64(8, 5).to_i128_signed(8), Some(5));
    assert_eq!(Value::x(8).to_i128_signed(8), None);
}

#[test]
fn inline_and_heap_agree() {
    // The inline (≤32-bit) and heap (>32-bit) forms must behave
    // identically — same ops, same equality, same padding.
    for w in [31usize, 32, 33, 40, 64] {
        let pat = 0x0123_4567_89AB_CDEFu64;
        let mask = if w >= 64 { u64::MAX } else { (1u64 << w) - 1 };
        let a = Value::from_u64(w, pat);
        let b = Value::from_u64(w, pat);
        assert_eq!(a, b);
        assert_eq!(a.to_u64(), Some(pat & mask)); // low min(w,64) bits
        assert_eq!(a.width(), w);
        let x = Value::x(w);
        assert!(x.has_meta());
        assert_eq!(x.bit(w - 1), VX);
        assert_eq!(x.bit(w), VX); // out of range
        let r = a.binop(BinOp::BOr, &x);
        assert_eq!(r.width(), w);
        assert!(r.has_meta());
    }
}

#[test]
fn padding_is_canonical_zero() {
    // Equality must not depend on how a value was assembled: from_u64
    // and bit-by-bit construction must compare equal, across the
    // inline/heap boundary too.
    let a = Value::from_u64(5, 0b1_0101);
    let mut b = Value::new(5, V0);
    for (i, s) in [V1, V0, V1, V0, V1].iter().enumerate() {
        b.set_bit(i, *s);
    }
    assert_eq!(a, b);
    let wide = Value::from_u64(40, 0xFF);
    let mut assembled = Value::x(40);
    for i in 0..8 {
        assembled.set_bit(i, V1);
    }
    for i in 8..40 {
        assembled.set_bit(i, V0);
    }
    assert_eq!(wide, assembled);
}

#[test]
fn x_propagates_through_and() {
    let a = Value::from_u64(4, 0b1100);
    let b = Value::x(4);
    let r = a.binop(BinOp::BAnd, &b);
    assert_eq!(r.bit(0), V0); // 0 & x = 0
    assert_eq!(r.bit(2), VX); // 1 & x = x
}

#[test]
fn bitwise_word_ops_match_tables() {
    // The known-equal-width word fast path must agree with the per-bit
    // tables for every bitwise operator.
    use BinOp::*;
    let ops = [BAnd, BOr, BXor, BXnor, BNand, BNor];
    for w in [1usize, 7, 16, 32, 33, 48] {
        for &x in [0u64, 0xA5, u64::MAX].iter() {
            for &y in [0u64, 0x5A, 0xFFFF].iter() {
                let a = Value::from_u64(w, x);
                let b = Value::from_u64(w, y);
                for op in ops {
                    let fast = a.binop(op, &b);
                    // Reference: fold the per-bit table by hand.
                    let expect_w = w;
                    let mut ok = true;
                    for i in 0..expect_w {
                        let r = fast.bit(i);
                        let (ab, bb) = (a.bit(i), b.bit(i));
                        let e = match op {
                            BAnd => and1(ab, bb),
                            BOr => or1(ab, bb),
                            BXor => xor1(ab, bb),
                            BXnor => xnor1(ab, bb),
                            BNand => nand1(ab, bb),
                            _ => nor1(ab, bb),
                        };
                        if r != e {
                            ok = false;
                        }
                    }
                    assert!(ok, "w={w} op={op:?} x={x} y={y}");
                }
            }
        }
    }
}

#[test]
fn strict_eq_compares_x() {
    let a = Value::x(4);
    let b = Value::x(4);
    assert_eq!(a.binop(BinOp::EqStrict, &b).to_u64(), Some(1));
    let c = Value::from_u64(4, 0);
    assert_eq!(a.binop(BinOp::EqStrict, &c).to_u64(), Some(0));
}

#[test]
fn nonstrict_eq_with_x_is_x() {
    let a = Value::x(4);
    let c = Value::from_u64(4, 0);
    let r = a.binop(BinOp::Eq, &c);
    assert_eq!(r.to_u64(), None); // X result
}

#[test]
fn arithmetic_and_resize() {
    let a = Value::from_u64(8, 200);
    let b = Value::from_u64(8, 100);
    assert_eq!(a.binop(BinOp::Add, &b).to_u64(), Some(44)); // wraps at 8 bits
    let w = a.resize(16);
    assert_eq!(w.to_u64(), Some(200));
    assert_eq!(w.width(), 16);
}

#[test]
fn concat_and_slice() {
    let a = Value::from_u64(4, 0xA);
    let b = Value::from_u64(4, 0x5);
    let c = Value::concat(&[a, b]); // a is MSB
    assert_eq!(c.to_u64(), Some(0xA5));
    let s = c.slice(3, 0);
    assert_eq!(s.to_u64(), Some(0x5));
}

#[test]
fn f64_roundtrip() {
    for f in [0.0, 1.5, -2.25, 7.5, 1e300, 1e-300, std::f64::consts::PI] {
        let v = Value::from_f64(f);
        assert_eq!(v.width(), 64);
        assert_eq!(v.to_f64(), Some(f));
    }
    assert_eq!(Value::x(64).to_f64(), None);
    assert_eq!(Value::from_u64(32, 5).to_f64(), None);
}

#[test]
fn pow() {
    let two = Value::from_u64(32, 2);
    let three = Value::from_u64(32, 3);
    assert_eq!(two.binop(BinOp::Pow, &three).to_u64(), Some(8));
    assert_eq!(three.binop(BinOp::Pow, &two).to_u64(), Some(9));
    assert_eq!(
        Value::from_u64(32, 5)
            .binop(BinOp::Pow, &Value::from_u64(32, 0))
            .to_u64(),
        Some(1)
    );
    // Overflow wraps at the value width: the low bits of the exact
    // result stay mathematically defined (2**100 ≡ 0 mod 2**32). The
    // old saturate-to-all-ones fallback made every overflowing pow
    // read as -1.
    assert_eq!(
        two.binop(BinOp::Pow, &Value::from_u64(32, 100)).to_u64(),
        Some(0)
    );
    // A negative base carries its sign in the bit pattern and wraps
    // like any overflow: (-2)**15 = -32768 (0xFFFF8000) — the old
    // checked_pow → u64::MAX fallback turned it into all-ones (-1),
    // which froze the cordic's negative-clamp conversion on it.
    let neg_two = Value::from_u64(32, 0xFFFFFFFE);
    assert_eq!(
        neg_two.binop(BinOp::Pow, &Value::from_u64(32, 15)).to_u64(),
        Some(0xFFFF8000)
    );
    assert_eq!(
        neg_two.binop(BinOp::Pow, &Value::from_u64(32, 14)).to_u64(),
        Some(0x4000) // (-2)**14 = 16384
    );
    // Unknown exponent → X.
    assert_eq!(two.binop(BinOp::Pow, &Value::x(32)).to_u64(), None);
}

#[test]
fn display_hex_and_bin() {
    let v = Value::from_u64(8, 0xA5);
    assert_eq!(v.display("h"), "a5");
    assert_eq!(v.display("b"), "10100101");
    let x = Value::x(4);
    assert_eq!(x.display("h"), "x");
}

#[test]
fn shifts() {
    let a = Value::from_u64(8, 1);
    let b = Value::from_u64(8, 3);
    assert_eq!(a.binop(BinOp::Shl, &b).to_u64(), Some(8));
    let c = Value::from_u64(8, 8);
    assert_eq!(c.binop(BinOp::Shr, &b).to_u64(), Some(1));
}

#[test]
fn rotates_stay_within_operand_width() {
    let v = Value::from_u64(8, 0x0F);
    let n = Value::from_u64(32, 4); // wide amount must not widen the result
    let rol = v.binop(BinOp::Rol, &n);
    let ror = v.binop(BinOp::Ror, &n);
    assert_eq!(rol.width(), 8);
    assert_eq!(rol.to_u64(), Some(0xF0));
    assert_eq!(ror.to_u64(), Some(0xF0));
    let one = Value::from_u64(32, 1);
    assert_eq!(v.binop(BinOp::Ror, &one).to_u64(), Some(0x87));
    // Arithmetic shift right sign-extends within the width.
    let s = Value::from_u64(8, 0xF0);
    assert_eq!(s.binop(BinOp::Sar, &one).to_u64(), Some(0xF8));
}

#[test]
fn swar_gather_matches_per_nibble_reference() {
    // gather_nibbles must equal the naive per-nibble fold for arbitrary
    // known-nibble words (and degrade gracefully on junk above bit 0, which
    // to_u64 gates out via NOT01 before calling).
    let mut st = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        st
    };
    for _ in 0..10_000 {
        let w = next() & SET; // force known nibbles (0/1) so low bit = state
        let mut want = 0u64;
        for i in 0..16 {
            want |= ((w >> (4 * i)) & 1) << i;
        }
        assert_eq!(gather_nibbles(w), want, "word {w:#x}");
    }
    // to_u64 end-to-end across widths, incl. heap width and X padding.
    for w in [1usize, 3, 16, 17, 32, 33, 63, 64, 65, 100] {
        let v = Value::from_u64(w, 0xDEAD_BEEF_CAFE_F00D);
        let masked = if w >= 64 {
            0xDEAD_BEEF_CAFE_F00D
        } else {
            0xDEAD_BEEF_CAFE_F00D & ((1u64 << w) - 1)
        };
        assert_eq!(v.to_u64(), Some(masked), "width {w}");
        assert_eq!(v.resize(w + 7).to_u64(), Some(masked), "resize up {w}");
        let tw = w.saturating_sub(5).max(1);
        let narrow = v.resize(tw);
        let expect = if tw >= 64 {
            masked
        } else {
            masked & ((1u64 << tw) - 1)
        };
        assert_eq!(narrow.to_u64(), Some(expect), "resize down {w} -> {tw}");
    }
    // X value: to_u64 None, resize up extends with X.
    let x = Value::x(8);
    assert_eq!(x.to_u64(), None);
    assert_eq!(x.resize(16).bit(15), VX);
    assert_eq!(x.resize(16).bit(0), VX);
    let z = Value::new(4, VZ);
    assert_eq!(z.resize(12).bit(11), VX, "Z extends as X");
}
