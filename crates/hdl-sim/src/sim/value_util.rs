//! Value ↔ text and bit-level helpers shared by the kernel and its
//! submodules: string packing, VHDL radix images, sign extension, and the
//! `truthy`/`eq_strict`/`lhs_sig` predicates. Child module of `sim` so it
//! can use the kernel's imports; re-exported through `use value_util::*`.

use super::*;
use hdl_syntax::expect_invariant;

/// Pack a string as a Value: first char in the high byte, MSB-first — the same
/// layout as VHDL/Verilog string literals.
pub(super) fn pack_str_value(s: &str) -> Value {
    let bytes = s.as_bytes();
    let n = bytes.len().max(1);
    let mut bits = vec![V0; n * 8];
    for (bi, &b) in bytes.iter().enumerate() {
        for j in 0..8 {
            bits[(n - 1 - bi) * 8 + j] = if (b >> j) & 1 == 1 { V1 } else { V0 };
        }
    }
    Value::from_bits(bits)
}

/// Inverse of [`pack_str_value`]: bytes of a packed string Value → String.
pub(super) fn unpack_str_value(v: &Value) -> String {
    let n = v.bits().len() / 8;
    let mut s = String::new();
    for bi in 0..n {
        let mut b = 0u8;
        for j in 0..8 {
            if v.bits().get((n - 1 - bi) * 8 + j) == Some(&V1) {
                b |= 1 << j;
            }
        }
        s.push(b as char);
    }
    s
}

/// VHDL `to_hstring`/`to_ostring`/`to_bstring` of a value (MSB-first digits).
pub(super) fn vhdl_radix_string(v: &Value, radix: u32) -> String {
    let bits_per = match radix {
        16 => 4,
        8 => 3,
        _ => 1,
    };
    let w = v.bits().len();
    let pad = (bits_per - (w % bits_per)) % bits_per;
    let mut out = String::new();
    let mut i = w + pad;
    while i > 0 {
        i -= bits_per;
        let mut digit = 0u32;
        let mut known = true;
        for j in 0..bits_per {
            let idx = i + j;
            let b = if idx < w { v.bits()[idx] } else { V0 };
            if b == V1 {
                digit |= 1 << j;
            } else if b != V0 {
                known = false;
            }
        }
        if radix == 2 {
            out.push(if known {
                if digit == 1 {
                    '1'
                } else {
                    '0'
                }
            } else {
                'X'
            });
        } else if known {
            out.push(
                expect_invariant!(
                    char::from_digit(digit, radix),
                    "digit < radix, so from_digit succeeds"
                )
                .to_ascii_uppercase(),
            );
        } else {
            out.push('X');
        }
    }
    out
}

/// Sign-extend `v` to `width` bits (VHDL signed semantics).
pub(super) fn sign_extend(v: &Value, width: usize) -> Value {
    let w = width.max(v.width()).max(1);
    let mut bits = vec![V0; w];
    bits[..v.width()].copy_from_slice(&v.bits());
    let sign = v.bit(v.width().saturating_sub(1));
    if sign != V0 && sign != V1 {
        bits[v.width()..w].fill(sign); // X/Z sign-extends as X/Z
    } else if sign == V1 {
        bits[v.width()..w].fill(V1);
    }
    Value::from_bits(bits)
}

pub(super) fn truthy(v: &Value) -> bool {
    v.to_u64().is_some_and(|x| x != 0)
}

/// Resize an owned value to `w` bits, moving it through when the width already
/// matches — the hot case on the assign path (a same-width NBA write must not
/// pay a repack/clone for a resize that is the identity).
///
/// VHDL targets of mismatched length keep their LEFTMOST elements (LRM 1076
/// left-to-right element correspondence; Questa applies the same lenient
/// extension): the value's HIGH bits. Verilog truncates to the low bits.
/// Real-marked values always take the plain resize — their bits are an f64
/// and the width already matches the real target.
///
/// The keep-high rule applies only when the value's width is a true
/// expression width: a widened `*` product (L+R+1, see `eval_bin_signed`).
/// The lowerer's conv folds with an unfoldable size argument (a subprogram
/// parameter) emit a 32-bit-width fallback resize, and an unconstrained
/// return crosses the frame in a 32-bit slot — for those the low bits ARE
/// the value, so they keep the plain resize. Values of 32 bits or fewer
/// cannot be distinguished from those artifacts.
///
/// The target side needs the same suspicion: an integer target (32-bit
/// slot) takes a scalar range truncation — the low bits — even when the
/// RHS carried a widened product (`flat_o <= a + b * c` on integers). The
/// flat signals carry no type class, so "target narrower than the
/// integer slot" stands in for "array target": mismatched-length assigns
/// in the sccore designs all target sub-32-bit vectors. A true 32-bit
/// vector target of a wide product keeps the low bits (known limitation).
pub(super) fn fit_width(v: Value, w: usize, vhdl: bool) -> Value {
    let w = w.max(1);
    if v.width() == w {
        return v;
    }
    if vhdl && !v.real && v.width() > 32 && v.width() > w && w < 32 {
        let lo = v.width() - w;
        let mut s = v.slice(v.width() - 1, lo);
        s.real = v.real;
        return s;
    }
    v.resize(w)
}

pub(super) fn eq_strict(a: &Value, b: &Value) -> bool {
    a.binop(BinOp::EqStrict, b).to_u64() == Some(1)
}

/// Clamp an evaluated slice's bounds to a signal's width — the shared
/// shape of every slice write and the NBA merge's range classification.
/// Mirrors the read path (`Value::slice`): clamp a reversed or oversized
/// dynamic slice instead of letting `msb - lsb` wrap. A reversed dynamic
/// bound (`sig(0 downto j)` with j>0) underflowed to usize::MAX here once
/// and the bit loop spun forever inside one call — unreachable by any
/// pump-level interrupt check.
///
/// `None` for a well-formed slice entirely beyond the signal's width:
/// no storage to change — callers drop the write instead of clamping it
/// onto the top bit (two clamped half-writes with different sources
/// would otherwise fight every fixpoint sweep and trip the
/// combinational-loop guard on an acyclic assign graph — a top signal
/// left narrow by an unbound generic, connected to a default-width
/// child port).
pub(super) fn clamp_slice_bounds(msb: usize, lsb: usize, len: usize) -> Option<(usize, usize)> {
    if msb >= lsb && lsb >= len {
        return None;
    }
    let msb = msb.min(len.saturating_sub(1));
    Some((msb, lsb.min(msb)))
}

pub(super) fn lhs_sig(e: &Expr) -> Option<FlatSigId> {
    match e {
        Expr::Sig(s) => Some(*s),
        _ => None,
    }
}

pub(super) fn string_of(v: &Value) -> String {
    // Interpret value bits as bytes, MSB chunk first (first char = high byte,
    // matching how string literals are packed and Value::concat orders parts).
    let mut bytes = Vec::new();
    for chunk in v.bits().chunks(8).rev() {
        let mut byte = 0u8;
        for (j, &b) in chunk.iter().enumerate() {
            if b == V1 {
                byte |= 1 << j;
            }
        }
        if byte != 0 {
            bytes.push(byte);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Resolve the three frame-slot positions of a `uniform(seed1, seed2, x)`
/// call: each argument must be a plain frame slot (LRM: inout/out formals
/// need variables) within `locals_len`. None when the call shape is
/// anything else.
pub(super) fn uniform_slots(args: &[Expr], locals_len: usize) -> Option<(usize, usize, usize)> {
    if args.len() != 3 {
        return None;
    }
    let slot = |a: &Expr| match a {
        Expr::Sig(s) if (*s as usize) < locals_len => Some(*s as usize),
        _ => None,
    };
    Some((slot(&args[0])?, slot(&args[1])?, slot(&args[2])?))
}

/// One step of the IEEE 1076 `math_real.UNIFORM` combined LCG (L'Ecuyer
/// 1988), mirrored from the standard package body: returns
/// `(seed1', seed2', x)` with `x` in (0, 1). Fully specified by this
/// arithmetic — no hidden state — so runs are reproducible across
/// simulators and repeated folds.
pub(super) fn uniform_step(seed1: i64, seed2: i64) -> (i64, i64, f64) {
    let k1 = seed1 / 53668;
    let mut s1 = 40014 * (seed1 - k1 * 53668) - k1 * 12211;
    if s1 < 0 {
        s1 += 2147483563;
    }
    let k2 = seed2 / 52774;
    let mut s2 = 16807 * (seed2 - k2 * 52774) - k2 * 2836;
    if s2 < 0 {
        s2 += 2147483547;
    }
    let z = s1 - s2;
    let x = if z > 0 {
        z as f64 / 2147483563.0
    } else {
        (z + 2147483563) as f64 / 2147483563.0
    };
    (s1, s2, x)
}
