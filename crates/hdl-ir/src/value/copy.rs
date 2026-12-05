//! The bulk nibble movers on `Value`: word-wise funnel-shift block copy
//! (`copy_nibs`) and the concat/slice family built on it. Split out of
//! `value.rs` to keep the core type module small; these are the hot paths of
//! the memory flat/distribute round trips and expression concat/slice eval.

use super::{mask_padding, set_nib, Value, VX};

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

impl Value {
    /// Concatenate: `parts[0]` is the most significant part (Verilog `{a, b}`).
    /// An all-real-parts concat (an array-of-real aggregate flowing into a
    /// call argument or slot) keeps the real marker — a 64-bit slice of the
    /// blob is an f64 word, and dropping the flag makes every element read
    /// decode its raw bit pattern.
    pub fn concat(parts: &[Value]) -> Value {
        let total: usize = parts.iter().map(|p| p.width()).sum();
        if total == 0 {
            return Value::x(1);
        }
        let real = parts.iter().all(|p| p.real) && !parts.is_empty();
        if std::env::var("CCT_DBG").is_ok() && real {
            eprintln!(
                "[cct] real concat total={} parts={:?}",
                total,
                parts
                    .iter()
                    .map(|p| (p.width(), p.real))
                    .collect::<Vec<_>>()
            );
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
            real,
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
}
