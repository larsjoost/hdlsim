//! Read-only constant-array support for AOT: `$const_idx` folded-literal
//! element reads and `__const_<name>` materialized memory signals.
//!
//! VHDL array-typed constants lower in two ways, both read-only:
//! - `$const_idx(val, i, w)` — element `i` (MSB-first) of a flat folded
//!   literal `val` with element width `w`; the index may be dynamic.
//! - `Idx(Sig(__const_<name>), i)` — a word read on a hidden memory signal
//!   materialized by `materialize_const_array`; emitted here as a plain
//!   Rust array initialized once at construction.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

/// True for read-only materialized-constant memories.
/// Uses the `origin` field set during lowering, not name parsing.
pub(super) fn is_const_mem(flat: &Flat, sid: SigId) -> bool {
    let sig = &flat.signals[sid as usize];
    sig.mem.is_some() && sig.origin == hdl_ir::ir::SignalOrigin::ConstMemory
}

/// True for const memories whose element width exceeds 128 bits.
/// These use chunked wide-signal storage instead of `[ty; depth]` arrays;
/// only constant part-selects of element reads are supported.
pub(super) fn is_wide_const_mem(flat: &Flat, sid: SigId) -> bool {
    let sig = &flat.signals[sid as usize];
    is_const_mem(flat, sid) && sig.width.max(1) > 128
}

/// True for any memory-backed signal (const or read-write).
pub(super) fn is_mem(flat: &Flat, sid: SigId) -> bool {
    flat.signals[sid as usize].mem.is_some()
}

/// True for a read-write (non-const) memory signal.
pub(super) fn is_rw_mem(flat: &Flat, sid: SigId) -> bool {
    let sig = &flat.signals[sid as usize];
    sig.mem.is_some() && sig.origin != hdl_ir::ir::SignalOrigin::ConstMemory
}

/// Total flat width of a signal: element width × depth for memories,
/// plain width otherwise.
pub(super) fn mem_flat_width(flat: &Flat, sid: SigId) -> usize {
    let sig = &flat.signals[sid as usize];
    match sig.mem {
        Some(depth) => sig.width.saturating_mul(depth.max(1)),
        None => sig.width,
    }
}

/// Effective width of a signal for AOT type-checking and width limits.
/// Const memories are stored as Rust arrays `[ty; depth]`, so only the
/// element width matters — their total flat width is unbounded. All
/// other signals (including read-write memories stored flat in
/// `self.sig[sid]`) use the total flat width.
pub(super) fn aot_sig_width(flat: &Flat, sid: SigId) -> usize {
    let sig = &flat.signals[sid as usize];
    if is_const_mem(flat, sid) {
        sig.width.max(1)
    } else {
        mem_flat_width(flat, sid)
    }
}

/// Validate a `$const_idx(val, i, w)` call's element width. Bare reads
/// require `w <= 128` (the result must fit in u128). Part-selects
/// (`Sel($const_idx(...), msb, lsb)`) are validated separately by
/// `check_const_idx_sel` — they read <=128 bits directly from the
/// chunked base without materializing the full element.
pub(super) fn check_const_idx_base_width(args: &[Expr]) -> Result<(), String> {
    if let Expr::Lit(wv) = &args[2] {
        let elem_w = super::codegen::value_to_u128(wv);
        if elem_w > 128 {
            return Err(format!(
                "$const_idx element width is {elem_w} bits (>128); \
                 use a part-select (msb downto lsb) with width <= 128"
            ));
        }
    }
    Ok(())
}

/// Validate a part-select or bit-select of a `$const_idx` call:
/// `Sel($const_idx(val, i, w), msb, lsb)` or `Idx($const_idx(val, i, w), b)`.
/// The select bounds must be constant, within the element width, and
/// extract <=128 bits. The element index `i` may be dynamic. Returns
/// `Some(result)` when `e` selects from a wide-element `$const_idx` call;
/// `None` otherwise (narrow elements and non-$const_idx selects use the
/// normal path).
pub(super) fn check_const_idx_sel(flat: &Flat, e: &Expr) -> Option<Result<(), String>> {
    let (inner, msb, lsb) = match e {
        Expr::Sel { e: inner, msb, lsb } => (inner, msb, lsb),
        Expr::Idx { e: inner, i } => (inner, i, i),
        _ => return None,
    };
    let Expr::Call { name, args, .. } = &**inner else {
        return None;
    };
    if name != hdl_ir::internal_names::FUNC_CONST_IDX || args.len() != 3 {
        return None;
    }
    let Expr::Lit(wv) = &args[2] else {
        return None;
    };
    let elem_w = super::codegen::value_to_u128(wv).max(1);
    if elem_w <= 128 {
        return None;
    }
    let bounds = match (super::expr::const_eval(msb), super::expr::const_eval(lsb)) {
        (Some(m), Some(l)) if m >= l && m < elem_w && (m - l + 1) <= 128 => Ok(()),
        (Some(_), Some(_)) => Err("$const_idx part-select out of range or too wide (>128)".into()),
        _ => Err("dynamic part-select on wide $const_idx element".into()),
    };
    if bounds.is_err() {
        return Some(bounds);
    }
    Some(super::funcall::wide::check_narrow_expr(flat, &args[1]))
}

/// Code string for the element-width bit mask of a memory word.
pub(super) fn mem_elem_mask(ty: &str, elem_w: usize) -> String {
    if elem_w >= 128 {
        format!("{ty}::MAX")
    } else {
        format!("{}{ty}", (1u128 << elem_w) - 1)
    }
}

/// Validate a `$const_idx(val, i, w)` call's arguments: the base and element
/// width must be literals; the index may be any supported expression.
pub(super) fn check_const_idx_args(args: &[Expr]) -> Result<(), String> {
    if !matches!(&args[0], Expr::Lit(_)) || !matches!(&args[2], Expr::Lit(_)) {
        return Err("non-constant $const_idx base/width".into());
    }
    Ok(())
}

/// Static width of a `$const_idx` call: the element width from the third
/// argument (a literal at every lowering site), matching the interpreter.
/// Elements wider than 128 bits return 1 — bare reads are rejected by
/// check_caps, so the width only matters for part-selects (which report
/// their own width via `select_width`).
pub(super) fn const_idx_width(args: &[Expr]) -> usize {
    match &args[2] {
        Expr::Lit(wv) => {
            let w = super::codegen::value_to_u128(wv).max(1) as usize;
            if w > 128 {
                1
            } else {
                w
            }
        }
        _ => 64,
    }
}

/// Static width of an `Idx` read: the element width for a memory word
/// read (const or read-write), 1 for a plain bit-select. Wide const
/// memories return 1 — bare element reads are rejected by check_caps,
/// so the width only matters for part-selects (which report their own).
pub(super) fn idx_width(flat: &Flat, e: &Expr) -> usize {
    match e {
        Expr::Sig(sid) if is_wide_const_mem(flat, *sid) => 1,
        Expr::Sig(sid) if is_mem(flat, *sid) => flat.signals[*sid as usize].width.max(1),
        _ => 1,
    }
}

/// Collect the const memories of a design as (sig_id, field_name, depth,
/// elem_width) for struct emission. Wide const memories (element width
/// >128) are excluded — they use chunked wide-signal storage instead.
pub(super) fn collect_const_mems(flat: &Flat) -> Vec<(SigId, String, usize, usize)> {
    flat.signals
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            s.mem.is_some()
                && s.origin == hdl_ir::ir::SignalOrigin::ConstMemory
                && !is_wide_const_mem(flat, *i as SigId)
        })
        .map(|(i, s)| {
            (
                i as SigId,
                format!("const_mem_{i}"),
                s.mem.unwrap_or(0),
                s.width.max(1),
            )
        })
        .collect()
}

impl Codegen<'_> {
    /// Code for `Sel($const_idx(val, i, w), msb, lsb)` when the element
    /// width `w` exceeds 128 bits. The part-select reads `msb-lsb+1` bits
    /// at offset `total - (idx+1)*w + lsb` directly from the chunked base,
    /// without materializing the full element. Static indices fold at
    /// compile time; dynamic indices use the `hdl_const_idx_wide` helper.
    /// Returns `None` when `e` is not a wide-element `$const_idx` call.
    pub(super) fn gen_const_idx_sel(&self, e: &Expr, msb: &Expr, lsb: &Expr) -> Option<String> {
        let Expr::Call { name, args, .. } = e else {
            return None;
        };
        if name != hdl_ir::internal_names::FUNC_CONST_IDX || args.len() != 3 {
            return None;
        }
        let Expr::Lit(v) = &args[0] else {
            return None;
        };
        let Expr::Lit(wv) = &args[2] else {
            return None;
        };
        let elem_w = super::codegen::value_to_u128(wv).max(1) as usize;
        if elem_w <= 128 {
            return None;
        }
        let (Some(m), Some(l)) = (self.const_eval(msb), self.const_eval(lsb)) else {
            return None;
        };
        let width = (m - l + 1) as usize;
        let l = l as usize;
        let total = v.width();
        let i = &args[1];
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= total / elem_w {
                    return Some(format!("0{}", self.ty));
                }
                let offset = total - (idx + 1) * elem_w + l;
                let slice = v.slice(offset, offset + width);
                let val = super::codegen::value_to_u128(&slice);
                Some(format!("{val}{}", self.ty))
            }
            None => Some(self.gen_const_idx_wide_dynamic(v, i, elem_w, total, l, width)),
        }
    }

    /// Dynamic-index chunked read for wide `$const_idx` bases. Emits an
    /// inline `&[u64]` chunk array read by the `hdl_const_idx_wide` helper.
    fn gen_const_idx_wide_dynamic(
        &self,
        v: &hdl_ir::Value,
        i: &Expr,
        elem_w: usize,
        total: usize,
        lsb: usize,
        width: usize,
    ) -> String {
        let chunks = super::wide::value_to_chunks(v, total.div_ceil(super::wide::CHUNK_BITS));
        let chunks_str = chunks
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let idx_code = self.gen_expr(i);
        self.uses_wide_const_idx.set(true);
        format!(
            "self.hdl_const_idx_wide(&[{chunks_str}], {total}, ({idx_code}) as u128, {elem_w}, {lsb}, {width}) as {}",
            self.ty
        )
    }

    /// Emit the `hdl_const_idx_wide` helper for `$const_idx` calls whose
    /// base literal exceeds 128 bits. The base is passed as an inline
    /// `&[u64]` chunk array (little-endian chunk order, matching
    /// `value_to_chunks`). Element `k` (MSB-first) starts at bit offset
    /// `total - (k+1)*elem_w`; `lsb` and `width` select a window within
    /// the element (bare reads use `lsb=0, width=elem_w`; part-selects
    /// pass the select bounds). `width` is always <= 128 (enforced by
    /// check_caps), so the result fits in u128.
    pub(super) fn emit_wide_const_idx_helper(&mut self) {
        if !self.uses_wide_const_idx.get() {
            return;
        }
        self.out.push_str("impl Sim {\n");
        self.out.push_str(
            r#"    fn hdl_const_idx_wide(&self, base: &[u64], total: usize, idx: u128, elem_w: usize, lsb: usize, width: usize) -> u128 {
        let num_elems = total / elem_w;
        if idx >= num_elems as u128 { return 0; }
        let mut src = total - (idx as usize + 1) * elem_w + lsb;
        let mut remaining = width;
        let mut dst = 0usize;
        let mut result = 0u128;
        while remaining > 0 {
            let wi = src / 64;
            let off = src % 64;
            let take = (64 - off).min(remaining).min(128 - dst);
            let mask: u64 = if take >= 64 { u64::MAX } else { (1u64 << take) - 1 };
            result |= (((base[wi] >> off) & mask) as u128) << dst;
            remaining -= take;
            src += take;
            dst += take;
        }
        result
    }
"#,
        );
        self.out.push_str("}\n\n");
    }

    /// Field name of the Rust array backing a const memory, if `sid` is one.
    pub(super) fn const_mem_field(&self, sid: SigId) -> Option<&str> {
        self.const_mems
            .iter()
            .find(|(id, _, _, _)| *id == sid)
            .map(|(_, name, _, _)| name.as_str())
    }

    /// Per-word init value for a const memory: word `w` is sliced from the
    /// flat init `Value` exactly like the interpreter's `init_mems` (word 0
    /// is the most-significant element). Returns 0 when there is no init.
    pub(super) fn const_mem_word_init(&self, sid: SigId, word: usize) -> u128 {
        let sig = &self.flat.signals[sid as usize];
        let Some(depth) = sig.mem else {
            return 0;
        };
        let w = sig.width.max(1);
        let Some(v) = &sig.init else {
            return 0;
        };
        if v.width() < w * depth {
            return 0;
        }
        let total = v.width();
        super::codegen::value_to_u128(&v.slice(total - 1 - word * w, total - (word + 1) * w))
    }

    /// `$const_idx(val, i, w)`: element `i` (MSB-first) of a flat constant
    /// array with element width `w`. `val` and `w` are literals (validated
    /// by check_caps); `i` may be dynamic. Matches the interpreter's
    /// `eval_const_idx`: element `a` is `v.slice(total-1-a*w, total-(a+1)*w)`,
    /// out-of-range reads return X (0 in 2-state AOT).
    ///
    /// Bases wider than 128 bits cannot be emitted as a single Rust
    /// literal. Static indices fold at compile time via `Value::slice`;
    /// dynamic indices emit the base as an inline chunk array read by the
    /// `hdl_const_idx_wide` helper.
    pub(super) fn gen_const_idx(&self, args: &[Expr]) -> String {
        let ty = self.ty;
        let Expr::Lit(v) = &args[0] else {
            return format!("0{ty}");
        };
        let Expr::Lit(wv) = &args[2] else {
            return format!("0{ty}");
        };
        let i = &args[1];
        let total = v.width();
        let elem_w = super::codegen::value_to_u128(wv).max(1) as usize;
        if elem_w == 0 || total < elem_w {
            return format!("0{ty}");
        }
        let num_elems = total / elem_w;
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= num_elems {
                    return format!("0{ty}");
                }
                if total > 128 {
                    let elem = v.slice(total - (idx + 1) * elem_w, total - idx * elem_w);
                    return format!("{}{ty}", super::codegen::value_to_u128(&elem));
                }
                self.gen_const_idx_narrow_static(v, idx, elem_w, total)
            }
            None => {
                if total > 128 {
                    return self.gen_const_idx_wide_dynamic(v, i, elem_w, total, 0, elem_w);
                }
                self.gen_const_idx_narrow_dynamic(v, i, elem_w, total, num_elems)
            }
        }
    }

    /// Static-index narrow `$const_idx`: shift/mask on a single u128 literal.
    fn gen_const_idx_narrow_static(
        &self,
        v: &hdl_ir::Value,
        idx: usize,
        elem_w: usize,
        total: usize,
    ) -> String {
        let ty = self.ty;
        let val_u128 = super::codegen::value_to_u128(v);
        let mask = mem_elem_mask(ty, elem_w);
        let shift = total - (idx + 1) * elem_w;
        if shift == 0 {
            format!("({val_u128}{ty} & {mask})")
        } else {
            format!("(({val_u128}{ty} >> {shift}) & {mask})")
        }
    }

    /// Dynamic-index narrow `$const_idx`: runtime shift/mask with bounds check.
    fn gen_const_idx_narrow_dynamic(
        &self,
        v: &hdl_ir::Value,
        i: &Expr,
        elem_w: usize,
        total: usize,
        num_elems: usize,
    ) -> String {
        let ty = self.ty;
        let idx_code = self.gen_expr(i);
        let val_u128 = super::codegen::value_to_u128(v);
        let mask = mem_elem_mask(ty, elem_w);
        format!(
            "(if ({idx_code}) < {num_elems}{ty} {{ (({val_u128}{ty} >> ({total}{ty} - (({idx_code}) + 1) * {elem_w}{ty}))) & {mask} }} else {{ 0{ty} }})"
        )
    }

    /// Emit the struct fields for all const memories.
    pub(super) fn emit_const_mem_fields(&mut self) {
        let ty = self.ty;
        for (_, name, depth, _) in &self.const_mems {
            writeln!(self.out, "    {name}: [{ty}; {depth}],")
                .expect("write to String is infallible");
        }
    }

    /// Emit the constructor initializers for all const memories.
    pub(super) fn emit_const_mem_ctor(&mut self) {
        let ty = self.ty;
        for (sid, name, depth, _) in &self.const_mems {
            let inits: Vec<String> = (0..*depth)
                .map(|w| format!("{}{ty}", self.const_mem_word_init(*sid, w)))
                .collect();
            writeln!(self.out, "            {name}: [{}],", inits.join(", "))
                .expect("write to String is infallible");
        }
    }

    /// Index read: a word read on a read-only const memory emits an array
    /// index; a word read on a read-write memory emits a part-select from
    /// the flat `self.sig[sid]` value (element `k` is MSB-first at shift
    /// `(depth - 1 - k) * elem_width`); anything else is a plain
    /// bit-select. The interpreter bounds-checks the index (out-of-range
    /// reads return X); AOT is 2-state so clamp to 0.
    pub(super) fn gen_idx(&self, e: &Expr, i: &Expr) -> String {
        let ty = self.ty;
        // Signal-storage paths key on flat.signals; a function-body slot
        // id is a frame local, not a signal — skip them there (same
        // guard as gen_sel; frame bit reads fall through to the
        // expression-level shift below).
        if self.func_slot_widths.is_none() {
            if let Some(code) = self.gen_const_idx_sel(e, i, i) {
                return code;
            }
            if let Expr::Sig(sid) = e {
                if is_wide_const_mem(self.flat, *sid) {
                    return format!("0{ty}");
                }
                if let Some(widx) = self.wide_index(*sid) {
                    if let Some(idx) = self.const_eval(i) {
                        return format!("self.wide_read({widx}, {idx}, 1)");
                    }
                }
                if let Some(field) = self.const_mem_field(*sid) {
                    let depth = self.flat.signals[*sid as usize].mem.unwrap_or(0);
                    let idx = self.gen_expr(i);
                    return format!(
                        "(if ({idx}) < {depth}{ty} {{ self.{field}[({idx}) as usize] }} else {{ 0{ty} }})"
                    );
                }
                if is_rw_mem(self.flat, *sid) {
                    return self.gen_rw_mem_idx(*sid, i);
                }
            }
        }
        let inner = self.gen_expr(e);
        // Bounds-check the bit read: an out-of-range index reads X in the
        // interpreter, which the 2-state model maps to 0. Unchecked, a
        // constant shift past the storage word does not compile (rustc
        // rejects `>> 100` on u64) and a dynamic one wraps the shift amount
        // and reads garbage bits.
        let bits = if ty == "u64" { 64 } else { 128 };
        let width = self.expr_width(e).min(bits);
        match self.const_eval(i) {
            Some(idx) => {
                if idx >= width as u128 {
                    format!("0{ty}")
                } else {
                    format!("(({inner} >> {idx}) & 1{ty})")
                }
            }
            None => {
                let idx_code = self.gen_expr(i);
                format!(
                    "(if ({idx_code}) < {width}{ty} {{ (({inner} >> ({idx_code})) & 1{ty}) }} else {{ 0{ty} }})"
                )
            }
        }
    }

    /// Word read on a read-write memory: part-select from the flat
    /// `self.sig[sid]` value. Element `k` (MSB-first) sits at bit offset
    /// `(depth - 1 - k) * elem_width`.
    fn gen_rw_mem_idx(&self, sid: SigId, i: &Expr) -> String {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        let mask = mem_elem_mask(ty, elem_w);
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= depth {
                    return format!("0{ty}");
                }
                let shift = (depth - 1 - idx) * elem_w;
                if shift == 0 {
                    format!("(self.sig[{sid}] & {mask})")
                } else {
                    format!("((self.sig[{sid}] >> {shift}) & {mask})")
                }
            }
            None => {
                let idx = self.gen_expr(i);
                format!(
                    "(if ({idx}) < {depth}{ty} {{ ((self.sig[{sid}] >> (({depth}{ty} - 1 - ({idx})) * {elem_w}{ty})) & {mask}) }} else {{ 0{ty} }})"
                )
            }
        }
    }
}
