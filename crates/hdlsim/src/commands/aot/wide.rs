//! Wide signal support: signals wider than 128 bits (that are not
//! const memories) are stored as chunked `Vec<u64>` in `self.wide`
//! instead of the flat `self.sig[sid]` slot. Only constant
//! part-select and bit-select reads/writes are supported; everything
//! else is rejected by check_caps and falls back to the interpreter.
//!
//! Bit `i` of a wide signal lives in chunk `i / 64` at bit `i % 64`
//! (little-endian chunk order, matching `Value::bits()`).

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

/// Bits per storage chunk.
pub(super) const CHUNK_BITS: usize = 64;

/// True if a signal needs wide (chunked) storage. This includes
/// non-const-memory signals with total width > 128 and const memories
/// whose individual elements exceed 128 bits (stored as flat chunked
/// data; only constant part-selects of element reads are supported).
pub(super) fn is_wide(flat: &Flat, sid: SigId) -> bool {
    super::const_mem::is_wide_const_mem(flat, sid)
        || (!super::const_mem::is_const_mem(flat, sid)
            && super::const_mem::aot_sig_width(flat, sid) > 128)
}

/// Width of a signal for expression type purposes. Wide signals
/// return 1 — whole-signal reads are rejected by check_caps, so the
/// width only matters for part-selects (which report their own width).
pub(super) fn expr_sig_width(flat: &Flat, sid: SigId) -> usize {
    if is_wide(flat, sid) {
        1
    } else {
        super::const_mem::aot_sig_width(flat, sid)
    }
}

/// Validate a continuous-assign LHS: wide signals are not supported
/// in continuous assigns (the assign codegen uses flat `self.sig[sid]`).
pub(super) fn check_cont_assign(flat: &Flat, lhs: &Expr) -> Result<(), String> {
    if super::lhs::lhs_sig_id(lhs).is_some_and(|sid| is_wide(flat, sid)) {
        return Err("wide signal in continuous assign".into());
    }
    Ok(())
}

/// Validate an assign's NBA flag: wide signals don't support
/// non-blocking assigns (sig_nba holds a single u128).
pub(super) fn check_nba(flat: &Flat, lhs: &Expr, nba: bool) -> Result<(), String> {
    if nba && super::lhs::lhs_sig_id(lhs).is_some_and(|sid| is_wide(flat, sid)) {
        return Err("NBA on wide signal".into());
    }
    Ok(())
}

/// Validate a sensitivity-list edge signal: wide signals can't be
/// edge-detected (sig_prev holds a single u128).
pub(super) fn check_edge_sig(flat: &Flat, sig: SigId) -> Result<(), String> {
    if is_wide(flat, sig) {
        return Err(format!(
            "wide signal '{}' in sensitivity list",
            flat.signals[sig as usize].name
        ));
    }
    Ok(())
}

/// Check wide-signal access restrictions. Returns `Some(result)` when
/// the expression directly accesses a wide signal (approved or
/// rejected); `None` when it doesn't involve a wide signal at the
/// current node, so normal checking continues.
pub(super) fn check_wide_access(flat: &Flat, e: &Expr, is_lhs: bool) -> Option<Result<(), String>> {
    let action = if is_lhs { "write" } else { "read" };
    match e {
        Expr::Sig(sid) if is_wide(flat, *sid) => Some(Err(format!(
            "whole-signal {action} on wide signal '{}'",
            flat.signals[*sid as usize].name
        ))),
        Expr::Sel { e: inner, msb, lsb } => {
            if let Expr::Idx { e: idx_e, i } = &**inner {
                if let Expr::Sig(sid) = &**idx_e {
                    if super::const_mem::is_wide_const_mem(flat, *sid) {
                        return Some(check_wide_const_mem_sel(flat, *sid, i, msb, lsb, action));
                    }
                }
            }
            let Expr::Sig(sid) = &**inner else {
                return None;
            };
            if !is_wide(flat, *sid) {
                return None;
            }
            Some(
                match (super::expr::const_eval(msb), super::expr::const_eval(lsb)) {
                    (Some(m), Some(l)) if m >= l && (m - l + 1) <= 128 => Ok(()),
                    _ => Err(format!("dynamic or wide select {action} on wide signal")),
                },
            )
        }
        Expr::Idx { e: inner, i } => {
            let Expr::Sig(sid) = &**inner else {
                return None;
            };
            if super::const_mem::is_wide_const_mem(flat, *sid) {
                return Some(Err(format!(
                    "whole-element {action} on wide const memory '{}'; \
                     use a part-select (msb downto lsb) with width <= 128",
                    flat.signals[*sid as usize].name
                )));
            }
            if !is_wide(flat, *sid) {
                return None;
            }
            Some(if super::expr::const_eval(i).is_some() {
                Ok(())
            } else {
                Err(format!("dynamic index {action} on wide signal"))
            })
        }
        _ => None,
    }
}

/// Validate a part-select of a wide const-memory element read:
/// `Sel(Idx(Sig(wide_const_mem), i), msb, lsb)`. The select bounds must
/// be constant with width <= 128; the element index `i` may be dynamic.
fn check_wide_const_mem_sel(
    flat: &Flat,
    sid: SigId,
    _i: &Expr,
    msb: &Expr,
    lsb: &Expr,
    action: &str,
) -> Result<(), String> {
    let elem_w = flat.signals[sid as usize].width.max(1);
    match (super::expr::const_eval(msb), super::expr::const_eval(lsb)) {
        (Some(m), Some(l)) if m >= l && m < elem_w as u128 && (m - l + 1) <= 128 => Ok(()),
        (Some(_), Some(_)) => Err(format!(
            "select bounds out of range or too wide for {action} on wide const memory"
        )),
        _ => Err(format!("dynamic select {action} on wide const memory")),
    }
}

/// One wide signal's storage shape.
pub(super) struct WideSignal {
    pub sid: SigId,
    pub n_chunks: usize,
}

/// Collect wide signals in signal-id order. A signal's wide index is
/// its position in this vector. Chunk count uses the total flat width
/// (element width × depth for memories) so wide const memories get
/// enough chunks for all elements.
pub(super) fn collect_wide(flat: &Flat) -> Vec<WideSignal> {
    flat.signals
        .iter()
        .enumerate()
        .filter(|(i, _)| is_wide(flat, *i as SigId))
        .map(|(i, _)| WideSignal {
            sid: i as SigId,
            n_chunks: super::const_mem::mem_flat_width(flat, i as SigId).div_ceil(CHUNK_BITS),
        })
        .collect()
}

/// Split a Value into 64-bit chunks (little-endian chunk order).
/// Bits beyond `n_chunks * 64` are dropped.
pub(super) fn value_to_chunks(v: &hdl_ir::Value, n_chunks: usize) -> Vec<u64> {
    let mut chunks = vec![0u64; n_chunks];
    for (i, b) in v.bits().iter().enumerate() {
        if *b == hdl_ir::value::V1 {
            let chunk = i / CHUNK_BITS;
            if chunk < n_chunks {
                chunks[chunk] |= 1u64 << (i % CHUNK_BITS);
            }
        }
    }
    chunks
}

impl Codegen<'_> {
    /// Code for `Sel(Idx(Sig(wide_const_mem), i), msb, lsb)`: a
    /// constant-width part-select of a wide const-memory element.
    /// Element `k` (MSB-first) sits at bit offset `(depth-1-k)*elem_w`
    /// in the flat chunked storage. Returns `None` when `sid` is not a
    /// wide const memory or the select bounds are not constant.
    pub(super) fn gen_wide_const_mem_sel(
        &self,
        sid: SigId,
        i: &Expr,
        msb: &Expr,
        lsb: &Expr,
    ) -> Option<String> {
        if !super::const_mem::is_wide_const_mem(self.flat, sid) {
            return None;
        }
        let widx = self.wide_index(sid)?;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        let ty = self.ty;
        let (Some(m), Some(l)) = (self.const_eval(msb), self.const_eval(lsb)) else {
            return None;
        };
        let width = m - l + 1;
        let l = l as usize;
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= depth {
                    return Some(format!("0{ty}"));
                }
                let offset = (depth - 1 - idx) * elem_w + l;
                Some(format!("self.wide_read({widx}, {offset}, {width})"))
            }
            None => {
                let idx_code = self.gen_expr(i);
                Some(format!(
                    "self.wide_read({widx}, (({depth}{ty} - 1 - ({idx_code})) * {elem_w}{ty} + {l}{ty}) as usize, {width})"
                ))
            }
        }
    }

    /// Emit the `wide` field initializer: one `vec![...]` per wide
    /// signal, chunked from the signal's init Value.
    pub(super) fn emit_wide_ctor(&mut self) {
        if self.wide_sigs.is_empty() {
            return;
        }
        writeln!(self.out, "            wide: vec![").expect("write to String is infallible");
        for w in &self.wide_sigs {
            let sig = &self.flat.signals[w.sid as usize];
            let chunks = match &sig.init {
                Some(v) => value_to_chunks(v, w.n_chunks),
                None => vec![0u64; w.n_chunks],
            };
            let init: Vec<String> = chunks.iter().map(|c| c.to_string()).collect();
            writeln!(self.out, "                vec![{}],", init.join(", "))
                .expect("write to String is infallible");
        }
        writeln!(self.out, "            ],").expect("write to String is infallible");
    }

    /// Emit the `wide_read`/`wide_write` helper methods for chunked
    /// wide-signal access. `width` is always <= 128 (enforced by
    /// check_caps). Signatures use the design's integer type `ty`;
    /// internals use u128 for shift safety.
    pub(super) fn emit_wide_helpers(&mut self) {
        if self.wide_sigs.is_empty() {
            return;
        }
        let ty = self.ty;
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        self.emit_wide_read_helper(ty);
        self.emit_wide_write_helper(ty);
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_wide_read_helper(&mut self, ty: &str) {
        writeln!(
            self.out,
            "    fn wide_read(&self, widx: usize, lsb: usize, width: usize) -> {ty} {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let words = &self.wide[widx];")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut result: u128 = 0;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut remaining = width;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut src = lsb;").expect("write to String is infallible");
        writeln!(self.out, "        let mut dst = 0usize;").expect("write to String is infallible");
        writeln!(self.out, "        while remaining > 0 {{")
            .expect("write to String is infallible");
        writeln!(self.out, "            let wi = src / 64;")
            .expect("write to String is infallible");
        writeln!(self.out, "            let off = src % 64;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let take = (64 - off).min(remaining).min(128 - dst);"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let mask: u64 = if take >= 64 {{ u64::MAX }} else {{ (1u64 << take) - 1 }};"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            result |= (((words[wi] >> off) & mask) as u128) << dst;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            remaining -= take;")
            .expect("write to String is infallible");
        writeln!(self.out, "            src += take;").expect("write to String is infallible");
        writeln!(self.out, "            dst += take;").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "        result as {ty}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }

    fn emit_wide_write_helper(&mut self, ty: &str) {
        writeln!(
            self.out,
            "    fn wide_write(&mut self, widx: usize, lsb: usize, width: usize, value: {ty}) {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let words = &mut self.wide[widx];")
            .expect("write to String is infallible");
        writeln!(self.out, "        let value = value as u128;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut remaining = width;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut dst = lsb;").expect("write to String is infallible");
        writeln!(self.out, "        let mut src = 0usize;").expect("write to String is infallible");
        writeln!(self.out, "        while remaining > 0 {{")
            .expect("write to String is infallible");
        writeln!(self.out, "            let wi = dst / 64;")
            .expect("write to String is infallible");
        writeln!(self.out, "            let off = dst % 64;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let take = (64 - off).min(remaining);"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let mask: u64 = if take >= 64 {{ u64::MAX }} else {{ (1u64 << take) - 1 }};"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let chunk = ((value >> src) as u64) & mask;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            words[wi] = (words[wi] & !(mask << off)) | (chunk << off);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            remaining -= take;")
            .expect("write to String is infallible");
        writeln!(self.out, "            dst += take;").expect("write to String is infallible");
        writeln!(self.out, "            src += take;").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }
}
