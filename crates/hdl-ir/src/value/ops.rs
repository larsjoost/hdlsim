//! `Value` binary and unary operators — `binop`, `arith`, `unop` with their
//! per-op-family helpers, and the per-bit 4-state logic tables they fold
//! through. Split out of `value.rs` to keep it at its standards baseline.
//!
//! Bitwise ops on known equal-width operands run as raw word operations (a
//! nibble holding 0/1 *is* the bit, so AND/OR/XOR on packed words are the
//! per-bit tables); everything else folds nibble-wise through the tables
//! below. Arithmetic reads both operands as u64 and repacks — no allocation
//! for inline-width results.

use super::{is_known, BinOp, UnOp, Value, SET, V0, V1, VDASH, VX};
use super::{nib, set_nib};

/// String-shape reconciliation between a narrow bit-packed value and a wide
/// byte-packed char string (chars MSB-first, first char in the high byte —
/// the string-literal packing). Both the loose and strict variants call
/// this: shape matters, not metavalueness (VHDL `=` lowers to EqStrict).
/// Two shapes compare equal:
/// - both sides are byte-packed char strings and the wide side carries whole
///   leading NUL chars (zero-extended return slot padding);
/// - the wide side is exactly 8× the narrow one and each byte is the char of
///   the corresponding bit (`to_bstring(v) = "1010"`).
fn eq_string_loose(a: &Value, b: &Value) -> bool {
    let (narrow, wide) = if a.width() <= b.width() {
        (a, b)
    } else {
        (b, a)
    };
    let nb = narrow.width();
    let ww = wide.width();
    if nb == 0 || ww == 0 || ww % 8 != 0 || !wide.is_known() || !narrow.is_known() {
        return false;
    }
    // Byte `bi` of a value read straight from the packed words — no
    // per-bit Vec materialization on this comparison hot path.
    let byte = |v: &Value, bi: usize| -> u8 {
        (0..8).fold(0u8, |acc, j| acc | (((v.bit(bi * 8 + j) == V1) as u8) << j))
    };
    let nbytes = ww / 8;
    // Padded char strings: `resize` zero-pads on the MSB side, which is the
    // FIRST-char end of the packing (char `c` lives at byte index
    // `nbytes - 1 - c`), so the padding occupies the high byte indices and
    // the narrow's bytes overlay the low ones in the same order.
    if nb % 8 == 0 {
        let nch = nb / 8;
        if nbytes > nch
            && (nch..nbytes).all(|bi| byte(wide, bi) == 0)
            && (0..nch).all(|bi| byte(wide, bi) == byte(narrow, bi))
        {
            return true;
        }
    }
    // Char-per-bit spelling of a bit vector.
    if ww == nb * 8 {
        return (0..nb)
            .all(|i| byte(wide, nbytes - nb + i) == if narrow.bit(i) == V1 { b'1' } else { b'0' });
    }
    false
}

impl Value {
    /// Bitwise/logical op with X/Z propagation. `strict` ops (===, !==) compare
    /// X/Z literally and never produce X.
    pub fn binop(&self, op: BinOp, rhs: &Value) -> Value {
        use BinOp::*;
        // Shift/rotate results have the left operand's width — the shift
        // amount must not widen the result. `*` widens to the sum of the
        // operand widths (numeric_std "*" returns unsigned(L'LENGTH +
        // R'LENGTH); integer/Verilog stores truncate to the target anyway,
        // so keeping the full product is exact there too).
        let w = if matches!(op, Shl | Shr | Sar | Rol | Ror) {
            self.width().max(1)
        } else if op == Mul {
            self.width().saturating_add(rhs.width()).max(1)
        } else {
            self.width().max(rhs.width()).max(1)
        };
        match op {
            Eq | Ne | EqStrict | NeStrict => self.compare_eq(op, rhs),
            Lt | Le | Gt | Ge => self.compare_ord(op, rhs),
            EqM => Value::from_u64(1, self.matches_case(rhs) as u64),
            NeM => Value::from_u64(1, !self.matches_case(rhs) as u64),
            LtM | LeM | GtM | GeM => self.compare_ord_m(op, rhs),
            LogAnd | LogOr => self.logical(op, rhs),
            Add | Sub | Mul | Div | Mod | Rem | Pow | Shl | Shr | Sar | Rol | Ror => {
                // Full-width arithmetic on the u64 readings — the per-bit
                // table result would be discarded wholesale.
                self.arith(op, rhs, w)
            }
            BAnd | BOr | BXor | BXnor | BNand | BNor => self.bitwise(op, rhs, w),
        }
    }

    /// Bitwise logic: raw word ops when both operands are known and equally
    /// wide (a 0/1 nibble is the bit itself), otherwise the per-bit tables —
    /// which also supply the X extension for missing bits of a narrower
    /// operand (`bit(i)` reads out-of-range as X).
    fn bitwise(&self, op: BinOp, rhs: &Value, w: usize) -> Value {
        use BinOp::*;
        if self.width() == rhs.width() && self.is_known() && rhs.is_known() {
            let (a, b) = (self.words(), rhs.words());
            let mut packed = Value::storage(w);
            let ws = packed.words_mut();
            for (j, word) in ws.iter_mut().enumerate() {
                let (av, bv) = (a[j], b[j]);
                *word = match op {
                    BAnd => av & bv,
                    BOr => av | bv,
                    BXor => av ^ bv,
                    BXnor => !(av ^ bv) & SET,
                    BNand => !(av & bv) & SET,
                    _ => !(av | bv) & SET,
                };
            }
            return Value {
                width: w as u32,
                real: false,
                packed,
            };
        }
        let mut packed = Value::storage(w);
        let ws = packed.words_mut();
        for i in 0..w {
            set_nib(ws, i, bit_op(op, self.bit(i), rhs.bit(i)));
        }
        Value {
            width: w as u32,
            real: false,
            packed,
        }
    }

    /// Equality and inequality, loose or strict. `strict` compares X/Z
    /// literally; the loose form is X when any compared bit is unknown.
    fn compare_eq(&self, op: BinOp, rhs: &Value) -> Value {
        use BinOp::*;
        let strict = matches!(op, EqStrict | NeStrict);
        if self.width() == rhs.width() {
            // Word equality decides the comparison; metavalues only matter
            // for the loose form (strict compares them literally, and equal
            // words are equal X's).
            let eq = self.words() == rhs.words() || eq_string_loose(self, rhs);
            if strict || (self.is_known() && rhs.is_known()) {
                let r = match op {
                    Eq | EqStrict => eq,
                    _ => !eq,
                };
                return Value::from_u64(1, r as u64);
            }
            return Value::x(1); // loose with metavalues: X regardless
        }
        let w = self.width().max(rhs.width());
        let (sw, rw) = (self.words(), rhs.words());
        let mut all_eq = true;
        // Operands are zero-extended to the wider width (unsigned
        // semantics: reg/wire/integer are all unsigned here).
        for i in 0..w {
            let a = if i < self.width() { nib(sw, i) } else { V0 };
            let b = if i < rhs.width() { nib(rw, i) } else { V0 };
            if strict {
                if a != b {
                    all_eq = false;
                }
            } else {
                if !is_known(a) || !is_known(b) {
                    return Value::x(1);
                }
                if a != b {
                    all_eq = false;
                }
            }
        }
        // eq_string_loose reconciles the bit-packed-literal vs
        // byte-packed-string shapes; it gates neither variant.
        all_eq = all_eq || eq_string_loose(self, rhs);
        let r = match op {
            Eq | EqStrict => all_eq,
            _ => !all_eq,
        };
        Value::from_u64(1, r as u64)
    }

    /// Ordering comparison; X when either side has unknown bits (`to_u64`
    /// is None for any unknown bit).
    fn compare_ord(&self, op: BinOp, rhs: &Value) -> Value {
        use BinOp::*;
        let (a, b) = (self.to_u64(), rhs.to_u64());
        let ord = match (a, b) {
            (Some(a), Some(b)) => match op {
                Lt => a < b,
                Le => a <= b,
                Gt => a > b,
                _ => a >= b,
            },
            _ => return Value::x(1),
        };
        Value::from_u64(1, ord as u64)
    }

    /// Matching relational: '-' would need wildcard-aware ordering;
    /// conservatively X when either side has a don't-care bit.
    fn compare_ord_m(&self, op: BinOp, rhs: &Value) -> Value {
        use BinOp::*;
        if self.has_state(VDASH) || rhs.has_state(VDASH) {
            return Value::x(1);
        }
        let (a, b) = (self.to_u64(), rhs.to_u64());
        let ord = match (a, b) {
            (Some(a), Some(b)) => match op {
                LtM => a < b,
                LeM => a <= b,
                GtM => a > b,
                _ => a >= b,
            },
            _ => return Value::x(1),
        };
        Value::from_u64(1, ord as u64)
    }

    /// Logical AND/OR: X if any operand bit unknown, else 0/1.
    fn logical(&self, op: BinOp, rhs: &Value) -> Value {
        use BinOp::*;
        let truth = |v: &Value| -> u8 {
            if v.has_meta() {
                VX
            } else if v.to_u64() == Some(0) {
                V0
            } else {
                V1
            }
        };
        let (a, b) = (truth(self), truth(rhs));
        let r = match op {
            LogAnd => and1(a, b),
            _ => or1(a, b),
        };
        Value::from_bit(r)
    }

    /// Full-width arithmetic on the known u64 readings; X unless both
    /// operands are known.
    fn arith(&self, op: BinOp, rhs: &Value, w: usize) -> Value {
        use BinOp::*;
        if matches!(op, Shl | Shr | Sar) && w > 64 {
            return self.arith_wide_shift(op, rhs, w);
        }
        let a = self.to_u64();
        let b = rhs.to_u64();
        match (a, b) {
            (Some(a), Some(b)) => {
                let r = match op {
                    // Unsigned readings: rem and mod coincide (LRM 7.2.5),
                    // so Rem takes Mod's arm.
                    Add | Sub | Mul | Div | Mod | Rem | Shl | Shr => match arith_basic(op, a, b) {
                        Some(r) => r,
                        None => return Value::x(w),
                    },
                    // Exponentiation wraps at the value width — the sign is
                    // carried by the bit pattern (arith_basic's pow read
                    // every negative base as an overflow: all-ones).
                    Pow => arith_pow(a, b, w),
                    Rol | Ror => arith_rotate(op, a, b, w),
                    // Arithmetic: sign-extend to i64, shift, keep low w bits.
                    Sar => arith_sar(a, b, w),
                    _ => unreachable!("arith: non-arith op"),
                };
                Value::from_u64(w, r)
            }
            _ => Value::x(w),
        }
    }

    /// Shift of a vector wider than 64 bits: the u64 fast path truncates
    /// at the payload boundary, so slide the full element sequence bit by
    /// bit. Logical (Shr) zero-fills, arithmetic (Sar) sign-fills, Shl
    /// zero-fills on the right. X/Z bits propagate.
    fn arith_wide_shift(&self, op: BinOp, rhs: &Value, w: usize) -> Value {
        use BinOp::*;
        let Some(count) = rhs.to_u64() else {
            return Value::x(w);
        };
        let count = count as usize;
        let fill = if matches!(op, Sar) {
            self.bit(w - 1)
        } else {
            V0
        };
        let src = |i: usize| -> u8 {
            match op {
                Shr | Sar => {
                    if i + count < w {
                        self.bit(i + count)
                    } else {
                        fill
                    }
                }
                Shl => {
                    if i >= count {
                        self.bit(i - count)
                    } else {
                        V0
                    }
                }
                _ => unreachable!(),
            }
        };
        Value::from_bits((0..w).map(src).collect())
    }

    pub fn unop(&self, op: UnOp) -> Value {
        use UnOp::*;
        match op {
            // Logical not: 1-bit result, 1 iff the operand is known zero.
            Not => {
                if !self.is_known() {
                    Value::x(1)
                } else {
                    Value::from_bit(if self.to_u64() == Some(0) { V1 } else { V0 })
                }
            }
            BNot => {
                let w = self.width().max(1);
                let mut packed = Value::storage(w);
                let ws = packed.words_mut();
                for i in 0..w {
                    set_nib(ws, i, bnot1(self.bit(i)));
                }
                Value {
                    width: w as u32,
                    real: false,
                    packed,
                }
            }
            RedAnd | RedNand | RedOr | RedNor | RedXor | RedXnor => reduce(op, self),
            Neg | Pos => self.neg_pos(op),
            Abs => self.abs(),
        }
    }

    /// Negate / pass-through: known values wrap at the operand width; an
    /// unknown operand stays unknown (X of the same width). A real-marked
    /// value's bits are an IEEE-754 pattern — negate the f64, never the
    /// raw bits.
    fn neg_pos(&self, op: UnOp) -> Value {
        if self.real {
            return match (op, self.to_f64()) {
                (UnOp::Neg, Some(x)) => Value::from_f64(-x),
                (UnOp::Pos, Some(x)) => Value::from_f64(x),
                _ => Value::x(64),
            };
        }
        if op == UnOp::Neg && self.is_known() {
            if let Some(v) = self.to_u64() {
                return Value::from_u64(self.width(), v.wrapping_neg());
            }
        }
        if !self.is_known() {
            return Value::x(self.width());
        }
        self.clone()
    }

    /// Absolute value: interpret the low `w` bits as two's complement and
    /// widen to i64 before negating; X when the operand is unknown. A
    /// real-marked value takes the f64 absolute value.
    fn abs(&self) -> Value {
        if !self.is_known() {
            return Value::x(self.width());
        }
        if self.real {
            return match self.to_f64() {
                Some(x) => Value::from_f64(x.abs()),
                None => Value::x(64),
            };
        }
        let w = self.width();
        let n = self.to_u64().unwrap_or(0);
        let x = if w < 64 && (n >> (w - 1)) & 1 == 1 {
            (n | (u64::MAX << w)) as i64
        } else {
            n as i64
        };
        Value::from_u64(w, x.unsigned_abs())
    }
}

/// `a ** b` as two's-complement wrapping exponentiation at `w` bits:
/// binary modular exponentiation keeping the low `w` bits of the exact
/// result (LRM integer `**` overflow is undefined; the low bits stay
/// mathematically defined, so a negative base wraps like the wrapping
/// Mul above).
fn arith_pow(a: u64, b: u64, w: usize) -> u64 {
    let m: u64 = if w >= 64 { u64::MAX } else { (1u64 << w) - 1 };
    let mut result: u64 = 1;
    let mut base = a & m;
    let mut e = b;
    while e > 0 {
        if e & 1 == 1 {
            result = result.wrapping_mul(base) & m;
        }
        base = base.wrapping_mul(base) & m;
        e >>= 1;
    }
    result
}

/// Wrapping add/sub/mul, checked division/modulo/pow, and logical shifts on
/// the known u64 readings; `None` marks the X results (division or modulo
/// by zero).
fn arith_basic(op: BinOp, a: u64, b: u64) -> Option<u64> {
    use BinOp::*;
    Some(match op {
        Add => a.wrapping_add(b),
        Sub => a.wrapping_sub(b),
        Mul => a.wrapping_mul(b),
        Div => {
            if b == 0 {
                return None;
            }
            a / b
        }
        Mod | Rem => {
            if b == 0 {
                return None;
            }
            a % b
        }
        Pow => {
            if b > 63 {
                u64::MAX
            } else {
                a.checked_pow(b as u32).unwrap_or(u64::MAX)
            }
        }
        // Shift counts never wrap: an HDL shift by >= the operand width
        // fills zeros (numeric_std SHL/SHR, Verilog <<) — `wrapping_shl`
        // would mask the count by 64 and return the operand for a
        // full-width shift (a 64-bit `SHL(a, 64)` evaluating to `a`).
        Shl => {
            if b >= 64 {
                0
            } else {
                a << b
            }
        }
        Shr => {
            if b >= 64 {
                0
            } else {
                a >> b
            }
        }
        _ => unreachable!("arith_basic: non-basic op"),
    })
}

/// Rotate left/right within the result width `w` (masked); `w >= 64` rotates
/// the full u64.
fn arith_rotate(op: BinOp, a: u64, b: u64, w: usize) -> u64 {
    use BinOp::*;
    let m = if w >= 64 { u64::MAX } else { (1u64 << w) - 1 };
    let a = a & m;
    if w >= 64 {
        if matches!(op, Rol) {
            a.rotate_left((b as u32) % 64)
        } else {
            a.rotate_right((b as u32) % 64)
        }
    } else {
        let sh = (b as u32) % (w as u32);
        if sh == 0 {
            a
        } else if matches!(op, Rol) {
            ((a << sh) | (a >> (w as u32 - sh))) & m
        } else {
            ((a >> sh) | (a << (w as u32 - sh))) & m
        }
    }
}

/// Arithmetic (sign-preserving) shift right: sign-extend to i64, shift, and
/// keep the low `w` bits.
fn arith_sar(a: u64, b: u64, w: usize) -> u64 {
    let sh = (b as u32) % 64;
    let sa: u64 = if w >= 64 {
        ((a as i64) >> sh) as u64
    } else if (a >> (w - 1)) & 1 == 1 {
        // negative: sign-extend then shift
        let ext = (a | (u64::MAX << w)) as i64;
        (ext >> sh) as u64
    } else {
        a >> sh
    };
    sa & (if w >= 64 { u64::MAX } else { (1u64 << w) - 1 })
}

/// Reductions produce 1 bit; fold with the operator's identity (AND/XNOR
/// seed 1, OR/XOR seed 0), then invert for the negated forms.
fn reduce(op: UnOp, v: &Value) -> Value {
    let w = v.width();
    let ws = v.words();
    let bit = |i: usize| nib(ws, i);
    match op {
        UnOp::RedAnd | UnOp::RedNand => {
            let acc = (0..w).fold(V1, |acc, i| and1(acc, bit(i)));
            Value::from_bit(if matches!(op, UnOp::RedNand) {
                bnot1(acc)
            } else {
                acc
            })
        }
        UnOp::RedOr | UnOp::RedNor => {
            let acc = (0..w).fold(V0, |acc, i| or1(acc, bit(i)));
            Value::from_bit(if matches!(op, UnOp::RedNor) {
                bnot1(acc)
            } else {
                acc
            })
        }
        _ => {
            let acc = (0..w).fold(V0, |acc, i| xor1(acc, bit(i)));
            Value::from_bit(if matches!(op, UnOp::RedXnor) {
                bnot1(acc)
            } else {
                acc
            })
        }
    }
}

// ---- per-bit 4-state logic tables (0/1/X/Z propagate as X) -------------------

pub(super) fn lift2(f: impl Fn(bool, bool) -> bool, a: u8, b: u8) -> u8 {
    if is_known(a) && is_known(b) {
        if f(a == V1, b == V1) {
            V1
        } else {
            V0
        }
    } else {
        VX
    }
}

pub(super) fn and1(a: u8, b: u8) -> u8 {
    if a == V0 || b == V0 {
        V0
    } else {
        lift2(|x, y| x && y, a, b)
    }
}

pub(super) fn or1(a: u8, b: u8) -> u8 {
    if a == V1 || b == V1 {
        V1
    } else {
        lift2(|x, y| x || y, a, b)
    }
}

pub(super) fn xor1(a: u8, b: u8) -> u8 {
    lift2(|x, y| x ^ y, a, b)
}

pub(super) fn xnor1(a: u8, b: u8) -> u8 {
    lift2(|x, y| !(x ^ y), a, b)
}

pub(super) fn nand1(a: u8, b: u8) -> u8 {
    bnot1(and1(a, b))
}

pub(super) fn nor1(a: u8, b: u8) -> u8 {
    bnot1(or1(a, b))
}

pub(super) fn bnot1(a: u8) -> u8 {
    if is_known(a) {
        if a == V1 {
            V0
        } else {
            V1
        }
    } else {
        VX
    }
}

fn bit_op(op: BinOp, a: u8, b: u8) -> u8 {
    match op {
        BinOp::BAnd => and1(a, b),
        BinOp::BOr => or1(a, b),
        BinOp::BXor => xor1(a, b),
        BinOp::BXnor => xnor1(a, b),
        BinOp::BNand => nand1(a, b),
        BinOp::BNor => nor1(a, b),
        _ => VX,
    }
}
