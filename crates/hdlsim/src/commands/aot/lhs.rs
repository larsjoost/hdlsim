//! LHS assignment codegen: part-select, bit-select, and concatenation
//! targets with read-modify-write semantics.

use super::codegen::Codegen;
use hdl_ir::Expr;
use std::fmt::Write as _;

/// Extract the base signal ID from an LHS expression, ignoring offsets.
/// Handles Sig, Sel, Idx, and Concat. Returns None for non-signal roots.
/// For Concat with multiple different base signals, returns the first one.
pub fn lhs_sig_id(e: &Expr) -> Option<u32> {
    match e {
        Expr::Sig(sid) => Some(*sid),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => lhs_sig_id(e),
        Expr::Concat(parts) => parts.iter().find_map(lhs_sig_id),
        _ => None,
    }
}

/// Collect all base signal IDs from an LHS expression (for Concat with
/// multiple target signals).
pub fn lhs_sig_ids(e: &Expr, out: &mut Vec<u32>) {
    match e {
        Expr::Sig(sid) => out.push(*sid),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => lhs_sig_ids(e, out),
        Expr::Concat(parts) => {
            for p in parts {
                lhs_sig_ids(p, out);
            }
        }
        _ => {}
    }
}

/// Clamp a constant select write like the kernel's `clamp_slice_bounds`:
/// a write with ordered bounds entirely beyond the signal's width is
/// dropped (`None`); anything else is clamped onto the in-range bits and
/// keeps the rhs low bits — a reversed range collapses to a single bit at
/// the clamped msb, which the kernel also never drops. Unclamped, the
/// emitted mask shift can panic the generator, index past the wide
/// storage, or produce a literal rustc rejects.
pub(super) fn clamp_sel_write(sig_w: u128, msb: u128, lsb: u128) -> Option<(u128, u128)> {
    if msb >= lsb && lsb >= sig_w {
        return None;
    }
    let msb = msb.min(sig_w.saturating_sub(1));
    let lsb = lsb.min(msb);
    Some((lsb, msb - lsb + 1))
}

impl Codegen<'_> {
    /// Find the base signal ID and absolute select bounds for an LHS
    /// expression. Returns (sig_id, abs_msb, abs_lsb) for Sel/Idx (both
    /// equal to the index for Idx), or the signal for Sig. Bounds compose
    /// additively on the inner lsb; the caller clamps them with
    /// clamp_sel_write, so reversed ranges cannot underflow here.
    pub fn lhs_base_sig(&self, e: &Expr) -> Option<(u32, u128, u128)> {
        match e {
            Expr::Sig(sid) => Some((*sid, 0, 0)),
            Expr::Sel { e, msb, lsb } => {
                let (sid, _, base_lsb) = self.lhs_base_sig(e)?;
                let l = self.const_eval(lsb)?;
                let m = self.const_eval(msb)?;
                Some((sid, base_lsb + m, base_lsb + l))
            }
            Expr::Idx { e, i } => {
                let (sid, _, base_lsb) = self.lhs_base_sig(e)?;
                let idx = self.const_eval(i)?;
                Some((sid, base_lsb + idx, base_lsb + idx))
            }
            _ => None,
        }
    }

    /// Compute the base offset from outer selects and the index code
    /// for an Idx LHS. Returns (constant_base_offset, index_code_string).
    pub fn lhs_idx_offset(&self, e: &Expr, i: &Expr) -> (u128, String) {
        let index_code = self.gen_expr(i);
        match e {
            Expr::Sig(_) => (0, index_code),
            Expr::Sel { e: inner, lsb, .. } => {
                let (base, _) = self.lhs_idx_offset(inner, i);
                let lsb_val = self.const_eval(lsb).unwrap_or(0);
                (base + lsb_val, index_code)
            }
            Expr::Idx {
                e: inner,
                i: inner_i,
            } => {
                let (base, _) = self.lhs_idx_offset(inner, i);
                let inner_val = self.const_eval(inner_i).unwrap_or(0);
                (base + inner_val, index_code)
            }
            _ => (0, index_code),
        }
    }

    fn emit_wide_sel_const(
        &mut self,
        sid: u32,
        msb: &Expr,
        lsb: &Expr,
        rhs_code: &str,
        pad: &str,
    ) -> bool {
        let Some(widx) = self.wide_index(sid) else {
            return false;
        };
        let (Some(m), Some(l)) = (self.const_eval(msb), self.const_eval(lsb)) else {
            return false;
        };
        let sig_w = self.sig_total_width(sid) as u128;
        // Clamp like the kernel's clamp_slice_bounds: a dropped write
        // emits nothing, anything else collapses onto the in-range bits.
        let Some((l, width)) = clamp_sel_write(sig_w, m, l) else {
            return true;
        };
        writeln!(
            self.out,
            "{pad}self.wide_write({widx}, {l}, {width}, {rhs_code});"
        )
        .expect("write to String is infallible");
        true
    }

    pub fn emit_assign_sel(
        &mut self,
        e: &Expr,
        msb: &Expr,
        lsb: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        if super::funcall::write::slot_sel(self, e, msb, lsb, rhs_code, nba, pad) {
            return;
        }
        if let Expr::Sig(sid) = e {
            if self.emit_wide_sel_const(*sid, msb, lsb, rhs_code, pad) {
                return;
            }
            if self.const_eval(msb).is_none() || self.const_eval(lsb).is_none() {
                self.emit_assign_sel_dynamic(*sid, msb, lsb, rhs_code, nba, pad);
                return;
            }
        }
        let Some((sid, abs_msb, abs_lsb)) = self.lhs_base_sig(&Expr::Sel {
            e: Box::new(e.clone()),
            msb: Box::new(msb.clone()),
            lsb: Box::new(lsb.clone()),
        }) else {
            writeln!(self.out, "{pad}// unsupported sel lhs")
                .expect("write to String is infallible");
            return;
        };
        // Clamp like the kernel's clamp_slice_bounds (see
        // clamp_sel_write): drop writes entirely beyond the signal, clamp
        // partially out-of-range ones onto the top bit.
        let Some((offset, width)) =
            clamp_sel_write(self.sig_total_width(sid) as u128, abs_msb, abs_lsb)
        else {
            writeln!(self.out, "{pad}// sel lhs out of range")
                .expect("write to String is infallible");
            return;
        };
        if width >= 128 || offset >= 128 {
            writeln!(self.out, "{pad}// sel lhs too wide").expect("write to String is infallible");
            return;
        }
        self.emit_sel_write_const(sid, rhs_code, offset, width, nba, pad);
    }

    /// Const part-select write: read-modify-write of the flat slot with
    /// the shifted mask. `offset`/`width` come from `clamp_sel_write`.
    fn emit_sel_write_const(
        &mut self,
        sid: u32,
        rhs_code: &str,
        offset: u128,
        width: u128,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        let mask = (1u128 << width) - 1;
        let shifted_mask = mask << offset;
        if nba {
            self.emit_nba_read_old(sid, pad);
            writeln!(
                self.out,
                "{pad}self.sig_nba[{sid}] = Some((old & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {offset}));"
            )
            .expect("write to String is infallible");
            self.emit_nba_x_zero(sid, pad);
        } else {
            self.emit_blocking_read_prev(sid, pad);
            writeln!(
                self.out,
                "{pad}self.sig[{sid}] = (self.sig[{sid}] & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {offset});"
            )
            .expect("write to String is infallible");
            self.emit_sig_x_zero(sid, pad);
        }
    }

    fn emit_assign_sel_dynamic(
        &mut self,
        sid: u32,
        msb: &Expr,
        lsb: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        self.uses_dynamic_sel_write.set(true);
        let width = self.sig_total_width(sid);
        let msb_code = self.gen_expr(msb);
        let lsb_code = self.gen_expr(lsb);
        if nba {
            self.emit_nba_read_old(sid, pad);
        } else {
            writeln!(self.out, "{pad}let old = self.sig[{sid}];")
                .expect("write to String is infallible");
        }
        writeln!(
            self.out,
            "{pad}if let Some(new_val) = self.hdl_sel_write(old, {rhs_code}, {msb_code}, {lsb_code}, {width}) {{"
        )
        .expect("write to String is infallible");
        if nba {
            writeln!(self.out, "{pad}    self.sig_nba[{sid}] = Some(new_val);")
                .expect("write to String is infallible");
            self.emit_nba_x_zero(sid, pad);
        } else {
            writeln!(self.out, "{pad}    self.sig_prev[{sid}] = old;")
                .expect("write to String is infallible");
            self.emit_sig_prev_x_snapshot(sid, pad);
            writeln!(self.out, "{pad}    self.sig[{sid}] = new_val;")
                .expect("write to String is infallible");
            self.emit_sig_x_zero(sid, pad);
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub fn emit_assign_idx(
        &mut self,
        e: &Expr,
        i: &Expr,
        rhs: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        if super::funcall::write::slot_idx(self, e, i, rhs_code, nba, pad) {
            return;
        }
        if let Expr::Sig(sid) = e {
            if let Some(widx) = self.wide_index(*sid) {
                if let Some(idx) = self.const_eval(i) {
                    writeln!(
                        self.out,
                        "{pad}self.wide_write({widx}, {idx}, 1, {rhs_code});"
                    )
                    .expect("write to String is infallible");
                    return;
                }
            }
            if super::const_mem::is_rw_mem(self.flat, *sid) {
                self.emit_assign_mem_idx(*sid, i, rhs, rhs_code, nba, pad);
                return;
            }
        }
        let Some(sid) = lhs_sig_id(&Expr::Idx {
            e: Box::new(e.clone()),
            i: Box::new(i.clone()),
        }) else {
            writeln!(self.out, "{pad}// unsupported idx lhs")
                .expect("write to String is infallible");
            return;
        };

        if let Some(idx_const) = self.const_eval(i) {
            let (base_offset, _) = self.lhs_idx_offset(e, i);
            self.emit_assign_idx_const(sid, base_offset + idx_const, rhs_code, nba, pad);
        } else {
            self.emit_assign_idx_dynamic(sid, e, i, rhs_code, nba, pad);
        }
    }

    /// Element write on a read-write memory: read-modify-write of the
    /// flat `self.sig[sid]` value. Element `k` (MSB-first) sits at bit
    /// offset `(depth - 1 - k) * elem_width` with an `elem_width`-bit
    /// mask.
    fn emit_assign_mem_idx(
        &mut self,
        sid: u32,
        i: &Expr,
        rhs: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        match self.const_eval(i) {
            Some(idx) => self.emit_assign_mem_idx_const(sid, idx as usize, rhs, rhs_code, nba, pad),
            None => self.emit_assign_mem_idx_dynamic(sid, i, rhs, rhs_code, nba, pad),
        }
    }

    fn emit_assign_mem_idx_const(
        &mut self,
        sid: u32,
        idx: usize,
        rhs: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        if idx >= depth {
            writeln!(self.out, "{pad}// mem idx out of range")
                .expect("write to String is infallible");
            return;
        }
        let mask = super::const_mem::mem_elem_mask(ty, elem_w);
        let shift = (depth - 1 - idx) * elem_w;
        let shifted_mask: u128 = if elem_w >= 128 {
            u128::MAX
        } else {
            ((1u128 << elem_w) - 1) << shift
        };
        if nba {
            self.emit_nba_read_old(sid, pad);
            writeln!(
                self.out,
                "{pad}self.sig_nba[{sid}] = Some((old & !{shifted_mask}{ty}) | (({rhs_code} & {mask}) << {shift}));"
            )
            .expect("write to String is infallible");
            if self.aot_4state() {
                let rhs_x = self.gen_expr_x_masked(rhs, elem_w);
                writeln!(
                    self.out,
                    "{pad}self.sig_nba_x[{sid}] = Some((self.sig_nba_x[{sid}].unwrap_or(0) & !{shifted_mask}{ty}) | (({rhs_x} & {mask}) << {shift}));"
                )
                .expect("write to String is infallible");
            }
        } else {
            self.emit_blocking_read_prev(sid, pad);
            writeln!(
                self.out,
                "{pad}self.sig[{sid}] = (self.sig[{sid}] & !{shifted_mask}{ty}) | (({rhs_code} & {mask}) << {shift});"
            )
            .expect("write to String is infallible");
            if self.aot_4state() {
                let rhs_x = self.gen_expr_x_masked(rhs, elem_w);
                writeln!(
                    self.out,
                    "{pad}self.sig_x[{sid}] = (self.sig_x[{sid}] & !{shifted_mask}{ty}) | (({rhs_x} & {mask}) << {shift});"
                )
                .expect("write to String is infallible");
            }
        }
    }

    fn emit_assign_mem_idx_dynamic(
        &mut self,
        sid: u32,
        i: &Expr,
        rhs: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        let mask = super::const_mem::mem_elem_mask(ty, elem_w);
        let idx_code = self.gen_expr(i);
        let inner = format!("{pad}    ");
        writeln!(self.out, "{pad}let midx: {ty} = {idx_code};")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}if midx < {depth}{ty} {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "{inner}let mshift: {ty} = ({depth}{ty} - 1 - midx) * {elem_w}{ty};"
        )
        .expect("write to String is infallible");
        if nba {
            self.emit_nba_read_old(sid, &inner);
            writeln!(
                self.out,
                "{inner}self.sig_nba[{sid}] = Some((old & !(({mask}) << mshift)) | (({rhs_code} & {mask}) << mshift));"
            )
            .expect("write to String is infallible");
            if self.aot_4state() {
                let rhs_x = self.gen_expr_x_masked(rhs, elem_w);
                writeln!(
                    self.out,
                    "{inner}self.sig_nba_x[{sid}] = Some((self.sig_nba_x[{sid}].unwrap_or(0) & !(({mask}) << mshift)) | (({rhs_x} & {mask}) << mshift));"
                )
                .expect("write to String is infallible");
            }
        } else {
            self.emit_blocking_read_prev(sid, &inner);
            writeln!(
                self.out,
                "{inner}self.sig[{sid}] = (self.sig[{sid}] & !(({mask}) << mshift)) | (({rhs_code} & {mask}) << mshift);"
            )
            .expect("write to String is infallible");
            if self.aot_4state() {
                let rhs_x = self.gen_expr_x_masked(rhs, elem_w);
                writeln!(
                    self.out,
                    "{inner}self.sig_x[{sid}] = (self.sig_x[{sid}] & !(({mask}) << mshift)) | (({rhs_x} & {mask}) << mshift);"
                )
                .expect("write to String is infallible");
            }
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_assign_idx_const(
        &mut self,
        sid: u32,
        offset: u128,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        // Skip out-of-range bit writes like the kernel's Value::set_bit
        // no-op (the dynamic path bounds-checks the same way). Unclamped,
        // the mask shift can panic the generator or emit a literal rustc
        // rejects.
        let width = self.flat.signals[sid as usize].width;
        if offset >= width as u128 || offset >= 128 {
            writeln!(self.out, "{pad}// idx lhs out of range")
                .expect("write to String is infallible");
            return;
        }
        let bit_mask = 1u128 << offset;
        if nba {
            self.emit_nba_read_old(sid, pad);
            writeln!(
                self.out,
                "{pad}self.sig_nba[{sid}] = Some((old & !{bit_mask}{ty}) | (({rhs_code} & 1{ty}) << {offset}));"
            )
            .expect("write to String is infallible");
            self.emit_nba_x_zero(sid, pad);
        } else {
            self.emit_blocking_read_prev(sid, pad);
            writeln!(
                self.out,
                "{pad}self.sig[{sid}] = (self.sig[{sid}] & !{bit_mask}{ty}) | (({rhs_code} & 1{ty}) << {offset});"
            )
            .expect("write to String is infallible");
            self.emit_sig_x_zero(sid, pad);
        }
    }

    fn emit_assign_idx_dynamic(
        &mut self,
        sid: u32,
        e: &Expr,
        i: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        let (base_offset, index_code) = self.lhs_idx_offset(e, i);
        let offset_expr = if base_offset == 0 {
            index_code
        } else {
            format!("({index_code} + {base_offset})")
        };
        let width = self.flat.signals[sid as usize].width;
        let inner = format!("{pad}    ");
        writeln!(self.out, "{pad}let idx: {ty} = {offset_expr};")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}if idx < {width}{ty} {{").expect("write to String is infallible");
        if nba {
            self.emit_nba_read_old(sid, &inner);
            writeln!(
                self.out,
                "{inner}self.sig_nba[{sid}] = Some((old & !({ty}::from(1u8) << idx)) | (({rhs_code} & 1{ty}) << idx));"
            )
            .expect("write to String is infallible");
            self.emit_nba_x_zero(sid, &inner);
        } else {
            self.emit_blocking_read_prev(sid, &inner);
            writeln!(
                self.out,
                "{inner}self.sig[{sid}] = (self.sig[{sid}] & !({ty}::from(1u8) << idx)) | (({rhs_code} & 1{ty}) << idx);"
            )
            .expect("write to String is infallible");
            self.emit_sig_x_zero(sid, &inner);
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub fn emit_assign_concat(
        &mut self,
        parts: &[Expr],
        rhs: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        let widths: Vec<usize> = parts.iter().map(|p| self.expr_width(p)).collect();
        let total: usize = widths.iter().sum();
        let mut offset = total;
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        let inner_pad = format!("{pad}    ");
        writeln!(self.out, "{inner_pad}let concat_val: {ty} = {rhs_code};")
            .expect("write to String is infallible");
        for (part, &w) in parts.iter().zip(widths.iter()) {
            offset -= w;
            let part_rhs = if offset == 0 {
                "concat_val".to_string()
            } else {
                format!("(concat_val >> {offset})")
            };
            let mask = if w >= 128 {
                format!("{}::MAX", ty)
            } else {
                format!("{}{ty}", (1u128 << w) - 1)
            };
            let masked_rhs = format!("({part_rhs} & {mask})");
            self.emit_assign_expr_str(part, rhs, &masked_rhs, nba, &inner_pad);
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    /// Emit an assignment where the RHS is already a code string.
    pub fn emit_assign_expr_str(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        match lhs {
            Expr::Sig(sid) => {
                if self.wide_index(*sid).is_some() {
                    writeln!(self.out, "{pad}// unsupported wide signal write")
                        .expect("write to String is infallible");
                    return;
                }
                if nba {
                    writeln!(self.out, "{pad}self.sig_nba[{sid}] = Some({rhs_code});")
                        .expect("write to String is infallible");
                    self.emit_nba_x_zero(*sid, pad);
                } else {
                    self.emit_blocking_read_prev(*sid, pad);
                    writeln!(self.out, "{pad}self.sig[{sid}] = {rhs_code};")
                        .expect("write to String is infallible");
                    self.emit_sig_x_zero(*sid, pad);
                }
            }
            Expr::Sel { e, msb, lsb } => {
                self.emit_assign_sel(e, msb, lsb, rhs_code, nba, pad);
            }
            Expr::Idx { e, i } => {
                self.emit_assign_idx(e, i, rhs, rhs_code, nba, pad);
            }
            _ => {
                writeln!(self.out, "{pad}// unsupported concat part lhs")
                    .expect("write to String is infallible");
            }
        }
    }

    fn emit_nba_read_old(&mut self, sid: u32, pad: &str) {
        if self.wide_index(sid).is_some() {
            writeln!(self.out, "{pad}let old = 0{};", self.ty)
                .expect("write to String is infallible");
            return;
        }
        writeln!(
            self.out,
            "{pad}let old = self.sig_nba[{sid}].unwrap_or(self.sig[{sid}]);"
        )
        .expect("write to String is infallible");
    }

    fn emit_blocking_read_prev(&mut self, sid: u32, pad: &str) {
        if self.wide_index(sid).is_some() {
            return;
        }
        writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, pad);
    }
}
