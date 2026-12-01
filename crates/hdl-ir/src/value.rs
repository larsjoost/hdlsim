//! Multi-state logic values — the shared data model of the simulator.
//!
//! Each bit is one of the nine VHDL `std_logic` states; Verilog uses the 4-state
//! subset (`0`, `1`, `X`, `Z`). Bits are stored LSB-first: `bit(0)` is bit 0.
//!
//! Representation: states are nibble-packed (4 bits each, 16 per u64 word),
//! so widths up to 64 live inline in four words and never touch the heap —
//! the scalar/bus/integer widths that dominate expression evaluation (the
//! umbrella design's median signal width is 52). Wider values spill to one
//! boxed word slice. This replaced a `Vec<u8>` per bit:
//! clones, binop results, and resizes of inline values are plain copies, and
//! known-ness / equality are word tests.
//!
//! Invariants:
//! - every stored nibble is one of the `V*` constants below;
//! - nibbles at positions ≥ `width` are always `V0` (padding), so word
//!   equality is value equality and out-of-range reads can still report `X`
//!   through [`Value::bit`] like a bit-select would;
//! - arithmetic/bitwise results propagate X/Z: if any operand bit is not 0/1,
//!   the corresponding result bit is X (except `===`/`!==`, which compare X/Z).

use serde::Serialize;
mod fmt;
mod ops;

#[cfg(test)]
mod tests;

/// Bit state constants (matching VHDL std_logic ordering where applicable).
pub const V0: u8 = 0;
pub const V1: u8 = 1;
pub const VX: u8 = 2;
pub const VZ: u8 = 3;
pub const VW: u8 = 4;
pub const VL: u8 = 5;
pub const VH: u8 = 6;
pub const VDASH: u8 = 7; // '-' (don't care)
pub const VU: u8 = 8; // 'U' (uninitialized)

pub fn is_known(b: u8) -> bool {
    b == V0 || b == V1
}

/// Is this bit X or Z (unknown / high-impedance)?
pub fn is_xz(b: u8) -> bool {
    matches!(b, VX | VZ | VW | VU)
}

/// `1` in every nibble — the additive unit for fill words and the mask of
/// the 0/1 sub-state each nibble carries.
const SET: u64 = 0x1111_1111_1111_1111;
/// Bits 1–3 of every nibble: nonzero iff any nibble holds a state above 1
/// (anything but 0/1) — the word-level known-ness test.
const NOT01: u64 = !SET;

/// Widths at or below this live in four inline words (16 nibbles each).
const INLINE_BITS: usize = 64;

#[derive(Clone, Debug)]
enum Packed {
    Inline([u64; 4]),
    Heap(Box<[u64]>),
}

#[derive(Clone, Debug)]
pub struct Value {
    /// HDL bit count. Constructors clamp 0 → 1; [`Value::from_bits`] keeps
    /// the given length (an empty state vector stays empty, as the old
    /// public field allowed).
    width: u32,
    /// Real-typed marker: the bits are an IEEE-754 f64 (VHDL `real`).
    /// Widths alone cannot tell a 64-bit vector from a real; function
    /// frames hold real formals/locals that only this marker identifies.
    /// Equality ignores it (same bits compare equal).
    pub real: bool,
    packed: Packed,
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width && self.words() == other.words()
    }
}

impl Eq for Value {}

/// State of bit `i` in a packed word slice.
#[inline]
fn nib(words: &[u64], i: usize) -> u8 {
    (words[i >> 4] >> ((i & 15) << 2)) as u8 & 0xF
}

/// Write state `b` to bit `i` of a packed word slice.
#[inline]
fn set_nib(words: &mut [u64], i: usize, b: u8) {
    let sh = (i & 15) << 2;
    words[i >> 4] = (words[i >> 4] & !(0xF << sh)) | (((b & 0xF) as u64) << sh);
}

/// Copy `len` nibbles `src[soff..soff+len]` into `dst` starting at nibble
/// `doff`, leaving every other dst nibble untouched. One funnel-shifted word
/// move per 16 nibbles instead of a `set_nib` call per nibble — concat,
/// slice, and the memory flat/distribute round trips are the hot bulk
/// movers. Source words past the end read as zero (padding), so partial
/// reads near the end of a value are safe.
pub(super) fn copy_nibs(dst: &mut [u64], doff: usize, src: &[u64], soff: usize, len: usize) {
    let last = doff + len;
    let mut j = doff >> 4;
    while j < dst.len() && j * 16 < last {
        let base = j * 16;
        let lo = base.max(doff) - base;
        let hi = (base + 16).min(last) - base;
        let span = hi - lo;
        let m = if span >= 16 {
            u64::MAX
        } else {
            ((1u64 << (4 * span)) - 1) << (4 * lo)
        };
        let sa = soff + base + lo - doff;
        let s0 = sa >> 4;
        let sh = (sa & 15) * 4;
        let mut w = src.get(s0).copied().unwrap_or(0) >> sh;
        if sh != 0 {
            w |= src.get(s0 + 1).copied().unwrap_or(0) << (64 - sh);
        }
        // The funnel puts src nibble `sa` at dst position 0, but the covered
        // range starts at position `lo` — slide it into place.
        w <<= 4 * lo;
        dst[j] = (dst[j] & !m) | (w & m);
        j += 1;
    }
}

/// The low 16 bits of `x` as nibbles: bit `i` → nibble `i`. Two byte-table
/// lookups replace the 16-iteration shift loop — `from_u64` builds every
/// arithmetic/logic result.
#[inline]
fn spread16(x: u64) -> u64 {
    SPREAD[(x & 0xFF) as usize] | SPREAD[((x >> 8) & 0xFF) as usize] << 32
}

/// Byte `b`'s bits spread to nibbles: bit `j` → nibble `j` (position 4j).
const fn spread_byte(b: u8) -> u64 {
    let mut r = 0u64;
    let mut j = 0;
    while j < 8 {
        r |= (((b >> j) & 1) as u64) << (4 * j);
        j += 1;
    }
    r
}

const fn make_spread() -> [u64; 256] {
    let mut t = [0u64; 256];
    let mut b = 0usize;
    while b < 256 {
        t[b] = spread_byte(b as u8);
        b += 1;
    }
    t
}

/// Compile-time byte table (2 KB) for nibble spread in `from_u64`.
static SPREAD: [u64; 256] = make_spread();

/// Gather the low bit of each of a word's 16 nibbles into 16 contiguous bits
/// (result bit `i` = bit 0 of nibble `i`). SWAR compaction — four
/// shift/or/and stages — replacing the old per-byte table loop: `to_u64` is
/// the hottest `Value` method (every arithmetic/compare binop reads both
/// operands through it), and table lookups cost more than the ALU chain.
/// Only meaningful for known (0/1) nibbles — `to_u64` gates on `NOT01`.
#[inline]
fn gather_nibbles(w: u64) -> u64 {
    let v = w & SET; // one candidate bit per nibble, at position 4i
    let v = (v | (v >> 3)) & 0x0303_0303_0303_0303; // byte m: nibbles 2m, 2m+1
    let v = (v | (v >> 6)) & 0x000F_000F_000F_000F; // 16-bit lane m: nibbles 4m..4m+3
    let v = (v | (v >> 12)) & 0x00FF_00FF_00FF_00FF; // 32-bit lane m: 8 nibbles
    (v | (v >> 24)) & 0x0000_FFFF // low 16 bits: all 16 nibbles
}

/// Zero the padding nibbles (positions ≥ `width`) of a packed word slice.
/// The inline form always carries four words, so widths that end inside a
/// word leave its high nibbles as padding.
#[inline]
fn mask_padding(words: &mut [u64], width: usize) {
    for (j, word) in words.iter_mut().enumerate() {
        let base = j * 16;
        if width <= base {
            *word = 0;
        } else if width - base < 16 {
            *word &= (1u64 << (4 * (width - base))) - 1;
        }
    }
}

impl Packed {
    #[inline]
    fn words(&self) -> &[u64] {
        match self {
            Packed::Inline(w) => w,
            Packed::Heap(h) => h,
        }
    }

    #[inline]
    fn words_mut(&mut self) -> &mut [u64] {
        match self {
            Packed::Inline(w) => w,
            Packed::Heap(h) => h,
        }
    }
}

impl Value {
    /// Fresh packed storage: `width` zeroed nibbles, inline when possible.
    fn storage(width: usize) -> Packed {
        if width <= INLINE_BITS {
            Packed::Inline([0; 4])
        } else {
            Packed::Heap(vec![0u64; width.div_ceil(16)].into_boxed_slice())
        }
    }

    #[inline]
    fn words(&self) -> &[u64] {
        self.packed.words()
    }

    #[inline]
    fn words_mut(&mut self) -> &mut [u64] {
        self.packed.words_mut()
    }

    /// Build a `width`-bit value with bit `i` holding `bit(i) & 0xF`.
    fn pack(width: usize, mut bit: impl FnMut(usize) -> u8) -> Value {
        let mut packed = Value::storage(width);
        let ws = packed.words_mut();
        for (j, word) in ws.iter_mut().enumerate() {
            let mut acc = 0u64;
            for k in 0..16 {
                let i = j * 16 + k;
                if i >= width {
                    break;
                }
                acc |= ((bit(i) & 0xF) as u64) << (4 * k);
            }
            *word = acc;
        }
        Value {
            width: width as u32,
            real: false,
            packed,
        }
    }

    pub fn new(width: usize, fill: u8) -> Value {
        let w = width.max(1);
        let fw = (fill as u64 & 0xF).wrapping_mul(SET);
        let mut packed = Value::storage(w);
        let ws = packed.words_mut();
        for word in ws.iter_mut() {
            *word = fw;
        }
        mask_padding(ws, w);
        Value {
            width: w as u32,
            real: false,
            packed,
        }
    }

    pub fn from_u64(width: usize, v: u64) -> Value {
        let w = width.max(1);
        let mut packed = Value::storage(w);
        let ws = packed.words_mut();
        for (j, word) in ws.iter_mut().enumerate() {
            *word = if j * 16 < 64 {
                spread16(v >> (16 * j))
            } else {
                0
            };
        }
        mask_padding(ws, w);
        Value {
            width: w as u32,
            real: false,
            packed,
        }
    }

    /// All-X value of the given width.
    pub fn x(width: usize) -> Value {
        Value::new(width, VX)
    }

    /// Single-bit value from a bit state constant (`V0`, `V1`, `VX`, …).
    pub fn from_bit(b: u8) -> Value {
        Value::from_bits(vec![b])
    }

    /// A value from per-bit states (LSB-first), not real-typed. The states
    /// must be the `V*` constants — rendering indexes the state table with
    /// them (the same invariant the old public field had).
    pub fn from_bits(bits: Vec<u8>) -> Value {
        Value::pack(bits.len(), |i| bits[i])
    }

    /// [`Value::from_bits`] plus the real-typed marker (IEEE-754 payload).
    pub fn from_bits_real(bits: Vec<u8>, real: bool) -> Value {
        let mut v = Value::from_bits(bits);
        v.real = real;
        v
    }

    /// 64-bit value holding the IEEE-754 bit pattern of `x` (a `real` signal).
    pub fn from_f64(x: f64) -> Value {
        let mut v = Value::from_u64(64, x.to_bits());
        v.real = true;
        v
    }

    /// Interpret a 64-bit value as f64 (real signals). None if not 64 known bits.
    pub fn to_f64(&self) -> Option<f64> {
        if self.width() != 64 || !self.is_known() {
            return None;
        }
        Some(f64::from_bits(self.to_u64()?))
    }

    /// The per-bit states, LSB-first. This materializes one byte per bit
    /// from the packed form — hot paths read states through [`Value::bit`]
    /// or the packed words instead.
    pub fn bits(&self) -> Vec<u8> {
        let ws = self.words();
        (0..self.width as usize).map(|i| nib(ws, i)).collect()
    }

    pub fn width(&self) -> usize {
        self.width as usize
    }

    pub fn bit(&self, i: usize) -> u8 {
        if i < self.width as usize {
            nib(self.words(), i)
        } else {
            VX // out-of-range read is X in Verilog
        }
    }

    pub fn set_bit(&mut self, i: usize, b: u8) {
        if i < self.width as usize {
            set_nib(self.words_mut(), i, b);
        }
    }

    /// Numeric value if all bits are 0/1, else None.
    pub fn to_u64(&self) -> Option<u64> {
        let ws = self.words();
        if ws.iter().any(|&w| w & NOT01 != 0) {
            return None;
        }
        // Padding nibbles are canonical 0, so gathering whole words — beyond
        // min(width, 64) bits as well — yields the same zero-extension the
        // per-nibble fold produced. Each word's 16 nibbles gather to 16
        // value bits via SWAR (`gather_nibbles`).
        let mut v = 0u64;
        for (k, &word) in ws.iter().take(4).enumerate() {
            v |= gather_nibbles(word) << (16 * k);
        }
        Some(v)
    }

    /// Numeric value sign-extended from the value's own width: a width-32
    /// `integer` holding -1 (`0xFFFF_FFFF`) is -1, not 4294967295. Range
    /// bounds and other signed-integer contexts need this — `to_u64`
    /// turns a negative bound into a near-2⁶⁴ count and range arithmetic
    /// underflows into runaway widths/depths.
    pub fn to_i64(&self) -> Option<i64> {
        let u = self.to_u64()?;
        let w = self.width().min(64) as u32;
        if w > 0 && w < 64 && (u >> (w - 1)) & 1 == 1 {
            Some(u as i64 - (1i64 << w))
        } else {
            Some(u as i64)
        }
    }

    /// Signed i128 reading with the sign bit at `w-1` (w ≤ 128): the signed
    /// comparison path in the kernel sign-extends both operands to the
    /// comparison width before ordering them. None unless every bit is 0/1.
    /// Bits beyond the value's own width read as 0 (zero-extended).
    pub fn to_i128_signed(&self, w: usize) -> Option<i128> {
        if !self.is_known() || w == 0 {
            return None;
        }
        let mut x: i128 = 0;
        for i in 0..w.min(128) {
            if self.bit(i) == V1 {
                x |= 1i128 << i;
            }
        }
        if w < 128 && self.bit(w - 1) == V1 {
            x |= -1i128 << w; // sign bit
        }
        Some(x)
    }

    pub fn is_known(&self) -> bool {
        self.words().iter().all(|&w| w & NOT01 == 0)
    }

    /// Whether any bit is a metavalue (x/z/w/…). X-only debug filters use
    /// this to catch transitions into unknown states.
    pub fn has_meta(&self) -> bool {
        !self.is_known()
    }

    /// Whether any bit holds state `s` (`VDASH` checks in matching compares).
    pub(super) fn has_state(&self, s: u8) -> bool {
        let ws = self.words();
        (0..self.width as usize).any(|i| nib(ws, i) == s)
    }

    /// Resize to `width` bits (zero-extend; Verilog unsigned default).
    pub fn resize(&self, width: usize) -> Value {
        let w = width.max(1);
        let src_w = self.width as usize;
        // Equal width is the hot case (assigns between same-width signals):
        // padding nibbles are canonical zero, so the value is already in
        // resize form and only needs a copy — skip the per-nibble repack.
        if w == src_w {
            return self.clone();
        }
        let ws = self.words();
        let meta = self.has_meta();
        // Word-wise copy: whole words move verbatim and whole extension words
        // are a fill constant (X when the source has metavalues, else 0).
        // Same result as the per-nibble repack, without a closure call per
        // bit — plus an in-word X fill, because the source's padding nibbles
        // are canonical zero while a metavalue source extends as X.
        let ext = if meta {
            (VX as u64).wrapping_mul(SET)
        } else {
            0
        };
        let mut packed = Value::storage(w);
        {
            let dst = packed.words_mut();
            let n = dst.len().min(ws.len());
            dst[..n].copy_from_slice(&ws[..n]);
            for word in &mut dst[n..] {
                *word = ext;
            }
            if meta && w > src_w {
                for (j, word) in dst.iter_mut().enumerate() {
                    let base = j * 16;
                    if base >= w {
                        break;
                    }
                    let lo = src_w.saturating_sub(base);
                    if lo >= 16 {
                        continue; // whole word is below src_w: pure source data
                    }
                    if base >= src_w {
                        *word = ext;
                        continue;
                    }
                    let hi = (w - base).min(16);
                    let m = if hi >= 16 {
                        u64::MAX
                    } else {
                        (1u64 << (4 * hi)) - 1
                    } & !((1u64 << (4 * lo)) - 1);
                    *word = (*word & !m) | (ext & m);
                }
            }
            mask_padding(dst, w);
        }
        Value {
            width: w as u32,
            real: self.real,
            packed,
        }
    }

    /// VHDL-2008 matching equality (`?=` / `case?`): choice bits of `VDASH`
    /// ('-') are wildcards; every other bit must be equal. Both sides are
    /// extended to the wider width first.
    pub fn matches_case(&self, choice: &Value) -> bool {
        let w = self.width().max(choice.width()).max(1);
        let a = self.resize(w);
        let b = choice.resize(w);
        let (aw, bw) = (a.words(), b.words());
        (0..w).all(|i| {
            let c = nib(bw, i);
            c == VDASH || nib(aw, i) == c
        })
    }

    /// Concatenate: `parts[0]` is the most significant part (Verilog `{a, b}`).
    pub fn concat(parts: &[Value]) -> Value {
        let total: usize = parts.iter().map(|p| p.width()).sum();
        if total == 0 {
            return Value::x(1);
        }
        let mut packed = Value::storage(total);
        let ws = packed.words_mut();
        let mut off = 0;
        for p in parts.iter().rev() {
            copy_nibs(ws, off, p.words(), 0, p.width());
            off += p.width();
        }
        Value {
            width: total as u32,
            real: false,
            packed,
        }
    }

    /// Concatenate with every part first `resize`d to `w` (kept low bits,
    /// zeros — or X for metavalue parts — padded at the top), `parts[0]`
    /// most significant. The memory flat/distribute round trips use this to
    /// build the whole-array image in one allocation instead of a
    /// clone+resize per word feeding `concat`.
    pub fn concat_resized(parts: &[Value], w: usize) -> Value {
        let w = w.max(1);
        let total = w * parts.len();
        if total == 0 {
            return Value::x(1);
        }
        let mut packed = Value::storage(total);
        let ws = packed.words_mut();
        for (k, el) in parts.iter().enumerate() {
            // Element 0 is the most significant part; its bits sit at the
            // low end of its `w`-wide field.
            let field = total - (k + 1) * w;
            let ew = el.width().min(w);
            copy_nibs(ws, field + (w - ew), el.words(), 0, ew);
            if ew < w && el.has_meta() {
                for i in 0..(w - ew) {
                    set_nib(ws, field + i, VX);
                }
            }
        }
        mask_padding(ws, total);
        Value {
            width: total as u32,
            real: false,
            packed,
        }
    }

    /// Slice `bits[lsb..=msb]` (inclusive, Verilog `[msb:lsb]`).
    pub fn slice(&self, msb: usize, lsb: usize) -> Value {
        let msb = msb.min(self.width().saturating_sub(1));
        let lsb = lsb.min(msb);
        let len = msb - lsb + 1;
        let mut packed = Value::storage(len);
        copy_nibs(packed.words_mut(), 0, self.words(), lsb, len);
        mask_padding(packed.words_mut(), len);
        Value {
            width: len as u32,
            real: false,
            packed,
        }
    }

    /// Copy of `self` with bits `[lsb..=msb]` replaced by `part` (zero-padded
    /// or truncated to the range width). Used by the parallel boundary
    /// exchange to splice one partition's owned element range into a split
    /// signal's image without touching the foreign elements around it.
    pub fn with_slice(&self, msb: usize, lsb: usize, part: &Value) -> Value {
        let msb = msb.min(self.width().saturating_sub(1));
        let lsb = lsb.min(msb);
        let ws = self.words();
        let ps = part.words();
        Value::pack(self.width(), |i| {
            if (lsb..=msb).contains(&i) {
                nib(ps, i - lsb)
            } else {
                nib(ws, i)
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    /// Exponentiation `**` (VHDL and Verilog); saturates on overflow.
    Pow,
    Shl,
    Shr,
    /// Arithmetic shift right (sign-preserving) — VHDL `sra`.
    Sar,
    /// Rotate left within the operand width — VHDL `rol`.
    Rol,
    /// Rotate right within the operand width — VHDL `ror`.
    Ror,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    EqStrict,
    NeStrict,
    /// VHDL-2008 matching equality `?=` — '-' bits in either operand are
    /// wildcards.
    EqM,
    /// VHDL-2008 matching inequality `?/= `.
    NeM,
    /// VHDL-2008 matching relational operators (`?<`, `?<=`, `?>`, `?>=`).
    /// Numeric compare when neither side has '-', else X.
    LtM,
    LeM,
    GtM,
    GeM,
    BAnd,
    BOr,
    BXor,
    BNand,
    BNor,
    BXnor,
    LogAnd,
    LogOr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum UnOp {
    Not,
    BNot,
    Neg,
    Pos,
    RedAnd,
    RedOr,
    RedXor,
    RedNand,
    RedNor,
    RedXnor,
    /// VHDL `abs x` — absolute value (two's complement).
    Abs,
}
