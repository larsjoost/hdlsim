//! `Value` rendering: `$display`-style formatting, compact log/watch
//! rendering, and the JSON serialization shared with the VCD sink. Split out
//! of `value.rs` to keep it at its standards baseline.
//!
//! Rendering reads states through `bit()` — one nibble extraction per bit,
//! MSB-first loops. Cold path (display/wave sinks); no materialization.

use serde::{ser::SerializeStruct, Serialize, Serializer};

use super::{is_known, Value, V0, V1, VZ};

impl Value {
    /// Compact single-token rendering for logs and watch lines. Real-typed
    /// values decode the f64; all-0/1 values print as `0b…` (≤8 bits) or
    /// `0x…`; anything with metavaluew prints one state letter per bit,
    /// MSB first (same alphabet as the JSON serialization, quoted so a
    /// leading `-` or letter cannot be read as a number).
    pub fn fmt_value(&self) -> String {
        if self.real {
            if let Some(u) = self.to_u64() {
                return format!("r={}", f64::from_bits(u));
            }
        }
        if !self.has_meta() {
            let w = self.width();
            if w <= 8 {
                let mut s = String::with_capacity(2 + w);
                s.push_str("0b");
                for i in (0..w).rev() {
                    s.push(if self.bit(i) == V1 { '1' } else { '0' });
                }
                return s;
            }
            let mut hex = String::with_capacity(2 + w.div_ceil(4));
            hex.push_str("0x");
            let (mut nib, mut n, mut used) = (0u8, 0u32, 0usize);
            for i in (0..w).rev() {
                nib = (nib << 1) | u8::from(self.bit(i) == V1);
                n += 1;
                used += 1;
                if n == 4 || used == w {
                    // Suppress leading zero nibbles on the first digit.
                    if !(hex.len() == 2 && nib == 0 && used < w) {
                        hex.push(char::from_digit(nib as u32, 16).unwrap_or('0'));
                    }
                    (nib, n) = (0, 0);
                }
            }
            return hex;
        }
        const L: &[u8; 9] = b"01xzwlh-u";
        let w = self.width();
        let mut s = String::with_capacity(1 + w);
        s.push('"');
        for i in (0..w).rev() {
            s.push(L[self.bit(i) as usize] as char);
        }
        s.push('"');
        s
    }

    /// Render for $display-style output: %h hex, %d decimal, %b binary, %o octal,
    /// %c char, %s string, %t time. X/Z shown as x/z.
    pub fn display(&self, fmt: &str) -> String {
        match fmt {
            "h" | "x" => self.grouped_digits(4, 16),
            "b" => (0..self.width())
                .rev()
                .map(|i| match self.bit(i) {
                    V1 => '1',
                    V0 => '0',
                    VZ => 'z',
                    _ => 'x',
                })
                .collect(),
            "d" => match self.to_u64() {
                Some(v) => v.to_string(),
                None => "x".repeat(self.width().div_ceil(4)),
            },
            "o" => self.grouped_digits(3, 8),
            "c" => match self.to_u64() {
                Some(v) if (v as u8).is_ascii() => ((v as u8) as char).to_string(),
                _ => "?".to_string(),
            },
            _ => format!("<{}>", fmt),
        }
    }

    /// Hex/octal digits, MSB-first: each group of `bits_per_group` bits is
    /// one digit in `base`, or `x` when any bit in the group is unknown.
    fn grouped_digits(&self, bits_per_group: usize, base: u32) -> String {
        let mut s = String::new();
        let groups = self.width().div_ceil(bits_per_group);
        for g in (0..groups).rev() {
            let mut v = 0u8;
            let mut unknown = false;
            for j in 0..bits_per_group {
                let b = self.bit(g * bits_per_group + j);
                if is_known(b) {
                    v |= ((b == V1) as u8) << j;
                } else {
                    unknown = true;
                }
            }
            s.push(if unknown {
                'x'
            } else {
                std::char::from_digit(v as u32, base).unwrap_or('?')
            });
        }
        s
    }
}

/// JSON output mirrors the VCD sink's two formats: an all-0/1 value is
/// `{"w": <bits>, "hex": "<value>"}` (4 bits per digit, MSB first, like every
/// hex tool), anything with x/z/metavalues is `{"w": <bits>, "bits": "<states>"}`
/// (one lowercase state letter per bit, MSB first, weak values included —
/// they must not alias to strong 0/1). Signal initializers dominate an IR
/// dump; per-bit JSON number arrays would be ~8× larger.
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        const D: &[u8; 16] = b"0123456789abcdef";
        const L: &[u8; 9] = b"01xzwlh-u";
        let w = self.width();
        let mut st = s.serialize_struct("Value", 2)?;
        st.serialize_field("w", &w)?;
        if !self.has_meta() {
            let mut hex = String::with_capacity(w.div_ceil(4));
            let (mut nib, mut n) = (0u8, 0u32);
            for i in (0..w).rev() {
                nib = (nib << 1) | u8::from(self.bit(i) == V1);
                n += 1;
                if n == 4 {
                    hex.push(D[nib as usize] as char);
                    (nib, n) = (0, 0);
                }
            }
            if n > 0 {
                hex.push(D[nib as usize] as char);
            }
            st.serialize_field("hex", &hex)?;
        } else {
            let bits: String = (0..w)
                .rev()
                .map(|i| L[self.bit(i) as usize] as char)
                .collect();
            st.serialize_field("bits", &bits)?;
        }
        st.end()
    }
}
