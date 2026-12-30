//! 4-state `Sv { val, x_mask }` struct emission (Goal B Phase 5 foundation).
//!
//! The struct is defined in generated code when `--aot-4state` is armed,
//! but not yet used — signal storage and operations remain 2-state.
//! Subsequent phases convert storage and operations incrementally.
//!
//! Step 3 adds the sidecar X-mask machinery: `sig_x` (Step 2) plus
//! `sig_nba_x` staging, synced at every write site, and `gen_expr_x`
//! computing exact X masks for the bitwise fragment (BAnd/BOr/BXor/BNot
//! over whole-signal reads and literals). Value code (`gen_expr`) is
//! deliberately untouched — the X mask is a pure sidecar, so 4-state
//! mode is value-identical to 2-state mode by construction.

use super::codegen::Codegen;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, SigId, Value};
use std::fmt::Write as _;

impl Codegen<'_> {
    /// Emit the 4-state `Sv { val, x_mask }` struct definition. Sized to
    /// the design's integer type (`u64` or `u128`).
    pub(super) fn emit_sv_struct(&mut self) {
        let ty = self.ty;
        let out = &mut self.out;
        writeln!(
            out,
            "/// 4-state value: `val` holds the 2-state bits, `x_mask`"
        )
        .expect("write to String is infallible");
        writeln!(
            out,
            "/// has 1-bits where the value is X. X positions in `val` are 0."
        )
        .expect("write to String is infallible");
        writeln!(out, "#[derive(Clone, Copy, Debug, PartialEq, Eq)]")
            .expect("write to String is infallible");
        writeln!(out, "#[allow(dead_code)]").expect("write to String is infallible");
        writeln!(out, "struct Sv {{").expect("write to String is infallible");
        writeln!(out, "    val: {ty},").expect("write to String is infallible");
        writeln!(out, "    x_mask: {ty},").expect("write to String is infallible");
        writeln!(out, "}}").expect("write to String is infallible");
        writeln!(out).expect("write to String is infallible");
        writeln!(out, "#[allow(dead_code)]").expect("write to String is infallible");
        writeln!(out, "impl Sv {{").expect("write to String is infallible");
        emit_sv_methods(out, ty);
        writeln!(out, "}}").expect("write to String is infallible");
        writeln!(out).expect("write to String is infallible");
    }

    /// Whether `--aot-4state` is armed for this run.
    pub(super) fn aot_4state(&self) -> bool {
        crate::commands::run_options().aot_4state
    }

    /// X-mask init for signal `i`: 0 for signals on separate const-mem/wide
    /// storage. Otherwise derived from the signal's init value — known 0/1
    /// bits start known, any metavalue bit (U/X/Z/W/L/H/-) starts X (the
    /// interpreter propagates X for non-0/1 bits in operations), and no
    /// init value at all means never written: every bit of the total flat
    /// width starts X. Sized so the emitted literal always fits the
    /// design's integer type.
    pub(super) fn sig_x_init(&self, i: usize) -> u128 {
        let sid = i as hdl_ir::SigId;
        if super::const_mem::is_const_mem(self.flat, sid) || super::wide::is_wide(self.flat, sid) {
            return 0;
        }
        let width = self.sig_total_width(sid);
        if width == 0 {
            return 0;
        }
        match &self.flat.signals[i].init {
            None if width >= 128 => u128::MAX,
            None => (1u128 << width) - 1,
            Some(v) => {
                let mut mask = 0u128;
                for (b, bit) in v.bits().iter().enumerate().take(128) {
                    if !hdl_ir::value::is_known(*bit) {
                        mask |= 1u128 << b;
                    }
                }
                mask
            }
        }
    }

    /// Emit the `sig_x` X-mask array field, parallel to `sig`. Written at
    /// the NBA commit; read by later 4-state phases (not yet — dead code
    /// allowed while the storage foundation lands).
    pub(super) fn emit_sig_x_field(&mut self, n_sig: usize) {
        let ty = self.ty;
        writeln!(self.out, "    #[allow(dead_code)]").expect("write to String is infallible");
        writeln!(self.out, "    sig_x: [{ty}; {n_sig}],").expect("write to String is infallible");
    }

    /// Emit the `sig_x` constructor array, parallel to the `sig` array.
    pub(super) fn emit_sig_x_array(&mut self, n_sig: usize) {
        let ty = self.ty;
        writeln!(self.out, "        let sig_x: [{ty}; {n_sig}] = [")
            .expect("write to String is infallible");
        for i in 0..n_sig {
            writeln!(self.out, "            {},", self.sig_x_init(i))
                .expect("write to String is infallible");
        }
        writeln!(self.out, "        ];").expect("write to String is infallible");
    }

    /// Emit the `sig_x` entry in the `Sim` struct literal.
    pub(super) fn emit_sig_x_entry(&mut self) {
        writeln!(self.out, "            sig_x,").expect("write to String is infallible");
    }

    /// Emit the `sig_prev_x` field, parallel to `sig_prev` (edge
    /// detection reads the pair under `--aot-4state`).
    pub(super) fn emit_sig_prev_x_field(&mut self, n_sig: usize) {
        let ty = self.ty;
        writeln!(self.out, "    #[allow(dead_code)]").expect("write to String is infallible");
        writeln!(self.out, "    sig_prev_x: [{ty}; {n_sig}],")
            .expect("write to String is infallible");
    }

    /// Emit the `sig_prev_x` entry in the `Sim` struct literal,
    /// initialized from `sig_x` like `sig_prev` is from `sig`.
    pub(super) fn emit_sig_prev_x_entry(&mut self) {
        writeln!(self.out, "            sig_prev_x: sig_x,")
            .expect("write to String is infallible");
    }

    /// Emit the `sig_nba_x` field: X masks staged alongside `sig_nba`.
    pub(super) fn emit_sig_nba_x_field(&mut self, n_sig: usize) {
        let ty = self.ty;
        writeln!(self.out, "    #[allow(dead_code)]").expect("write to String is infallible");
        writeln!(self.out, "    sig_nba_x: [Option<{ty}>; {n_sig}],")
            .expect("write to String is infallible");
    }

    /// Emit the `sig_nba_x` entry in the `Sim` struct literal.
    pub(super) fn emit_sig_nba_x_entry(&mut self, n_sig: usize) {
        writeln!(self.out, "            sig_nba_x: [None; {n_sig}],")
            .expect("write to String is infallible");
    }

    /// Stage a zero X mask alongside an NBA write at a non-fragment site
    /// (part-select, delayed, memory writes). No-op unless `--aot-4state`
    /// is armed. Staging zero (not leaving the slot stale) keeps the mask
    /// consistent with the staged value.
    pub(super) fn emit_nba_x_zero(&mut self, sid: u32, pad: &str) {
        if !self.aot_4state() {
            return;
        }
        writeln!(self.out, "{pad}self.sig_nba_x[{sid}] = Some(0);")
            .expect("write to String is infallible");
    }

    /// Write a zero X mask at a direct (non-NBA) signal write site.
    /// No-op unless `--aot-4state` is armed. Zero is the known-side
    /// approximation: value code is untouched, so this never corrupts
    /// 2-state values, only loses X-fidelity until later steps convert
    /// more write forms.
    pub(super) fn emit_sig_x_zero(&mut self, sid: u32, pad: &str) {
        if !self.aot_4state() {
            return;
        }
        writeln!(self.out, "{pad}self.sig_x[{sid}] = 0;").expect("write to String is infallible");
    }

    /// Stage the exact fragment X mask for a whole-signal NBA write.
    /// No-op unless `--aot-4state` is armed.
    pub(super) fn emit_nba_x_stage(&mut self, sid: u32, rhs: &Expr, width: usize, pad: &str) {
        if !self.aot_4state() {
            return;
        }
        let x = self.gen_expr_x_masked(rhs, width);
        writeln!(self.out, "{pad}self.sig_nba_x[{sid}] = Some({x});")
            .expect("write to String is infallible");
    }

    /// Write the exact fragment X mask at a whole-signal blocking write.
    /// No-op unless `--aot-4state` is armed.
    pub(super) fn emit_sig_x_write(&mut self, sid: u32, rhs: &Expr, width: usize, pad: &str) {
        if !self.aot_4state() {
            return;
        }
        let x = self.gen_expr_x_masked(rhs, width);
        writeln!(self.out, "{pad}self.sig_x[{sid}] = {x};").expect("write to String is infallible");
    }

    /// Snapshot the X mask alongside a `sig_prev[sid] = ...` snapshot.
    /// Call immediately after the sig_prev snapshot, before the write
    /// updates `sig_x`, so the pair stays consistent. No-op unless
    /// `--aot-4state` is armed.
    pub(super) fn emit_sig_prev_x_snapshot(&mut self, sid: u32, pad: &str) {
        if !self.aot_4state() {
            return;
        }
        writeln!(self.out, "{pad}self.sig_prev_x[{sid}] = self.sig_x[{sid}];")
            .expect("write to String is infallible");
    }

    /// Known-ness conditions to append to a Pos/Neg edge condition when
    /// `--aot-4state` is armed (empty otherwise). Interpreter semantics
    /// (hdl-sim `eval_edge`): an edge fires only when cur and prev are
    /// exact known states — any metavalue in either blocks the edge.
    /// `sid_expr` is the generated-code signal index expression (`{sid}`
    /// format args are handled by the caller; pass e.g. `"{sid}"` or
    /// `"sid"`).
    pub(super) fn edge_x_known(&self, sid_expr: &str) -> String {
        if !self.aot_4state() {
            return String::new();
        }
        format!(" && self.sig_prev_x[{sid_expr}] == 0 && self.sig_x[{sid_expr}] == 0")
    }

    /// X-mask code for expression `e`: exact for the bitwise fragment
    /// (BAnd/BOr/BXor/BNot over whole-signal reads and literals), `0{ty}`
    /// for everything else (known-side approximation — value code is
    /// untouched, so this can never corrupt 2-state values, only lose
    /// X-fidelity until later steps convert more expression forms).
    pub(super) fn gen_expr_x(&self, e: &Expr) -> String {
        self.fragment_x(e)
            .unwrap_or_else(|| format!("0{}", self.ty))
    }

    /// `gen_expr_x` masked to `width` bits, mirroring the value masking
    /// at write sites. Required because the OR formula's `!` terms set
    /// bits above the expression width.
    pub(super) fn gen_expr_x_masked(&self, e: &Expr, width: usize) -> String {
        let x = self.gen_expr_x(e);
        if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({x}) & {mask}")
        } else {
            x
        }
    }

    /// Exact X-mask code for fragment expressions; `None` when `e` is
    /// outside the fragment. The formulas are the validated ones from
    /// the Phase 5.2 prototype; value codes come from `gen_expr`.
    pub(super) fn fragment_x(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Lit(v) => Some(format!("{}{}", lit_x_mask(v), self.ty)),
            Expr::Sig(sid) => {
                if self.func_slot_widths.is_some()
                    || super::const_mem::is_const_mem(self.flat, *sid)
                    || super::wide::is_wide(self.flat, *sid)
                {
                    None
                } else {
                    Some(format!("self.sig_x[{sid}]"))
                }
            }
            Expr::Signed(e) => self.fragment_x(e),
            Expr::Un { op: UnOp::BNot, e } => self.fragment_x(e),
            Expr::Sel { e, msb, lsb } => self.sel_x(e, msb, lsb),
            Expr::Idx { e, i } => self.idx_x(e, i),
            Expr::Bin { op, l, r } => self.binop_x(*op, l, r),
            Expr::Replicate { count, e } => self.replicate_x(count, e),
            Expr::Stream { e, slice } => {
                let inner_x = self.fragment_x(e)?;
                let width = self.expr_width(e);
                let ty = self.ty;
                Some(format!(
                    "(self.hdl_stream_x(({inner_x}) as u128, {width}, {}) as {ty})",
                    (*slice).max(1)
                ))
            }
            _ => None,
        }
    }

    /// X-mask for a replicate: zero count yields all-X (the interpreter
    /// fills the target with X); non-zero count replicates the inner X
    /// mask at intervals of the inner width, mirroring `gen_replicate`.
    fn replicate_x(&self, count: &Expr, e: &Expr) -> Option<String> {
        let n = super::expr_gen::effective_count(count)?;
        let ty = self.ty;
        if n == 0 {
            return Some(format!("{ty}::MAX"));
        }
        let inner_x = self.fragment_x(e)?;
        let w = self.expr_width(e);
        if w == 0 {
            return None;
        }
        let n = n as usize;
        let mut result = format!("({inner_x})");
        for i in 1..n {
            result = format!("{result} | (({inner_x}) << {})", i * w);
        }
        Some(result)
    }

    /// X-mask for bitwise binary operations (BAnd/BOr/BXor) with
    /// mixed-width X-extension. Strict comparisons (===/!==) never
    /// produce X. Returns `None` for other ops.
    fn binop_x(&self, op: BinOp, l: &Expr, r: &Expr) -> Option<String> {
        if matches!(
            op,
            BinOp::EqStrict | BinOp::NeStrict | BinOp::EqM | BinOp::NeM
        ) {
            return Some(format!("0{}", self.ty));
        }
        if matches!(
            op,
            BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::LtM
                | BinOp::LeM
                | BinOp::GtM
                | BinOp::GeM
        ) {
            let xa = self.fragment_x(l)?;
            let xb = self.fragment_x(r)?;
            let ty = self.ty;
            return Some(format!("{ty}::from((({xa}) != 0) || (({xb}) != 0))"));
        }
        let w = self.expr_width(l).max(self.expr_width(r));
        let xa = self.operand_x(l, w)?;
        let xb = self.operand_x(r, w)?;
        match op {
            BinOp::BAnd => {
                let va = self.gen_expr(l);
                let vb = self.gen_expr(r);
                Some(format!(
                    "((({xa}) | ({xb})) & (({va}) | ({xa})) & (({vb}) | ({xb})))"
                ))
            }
            BinOp::BOr => {
                let va = self.gen_expr(l);
                let vb = self.gen_expr(r);
                Some(format!(
                    "((({xa}) | ({xb})) & !((({va}) & !({xa}))) & !((({vb}) & !({xb}))))"
                ))
            }
            BinOp::BXor => Some(format!("((({xa}) | ({xb})))")),
            _ => None,
        }
    }

    /// X-aware strict comparison (=== / !==) for 4-state mode. Both
    /// operands must have fragment X masks; otherwise falls back to the
    /// 2-state comparison. Strict equality compares value AND X mask.
    pub(super) fn gen_strict_compare_x(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        lhs: &str,
        rhs: &str,
    ) -> String {
        let ty = self.ty;
        let (Some(xl), Some(xr)) = (self.fragment_x(l), self.fragment_x(r)) else {
            return match op {
                BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
                _ => format!("{ty}::from({lhs} != {rhs})"),
            };
        };
        match op {
            BinOp::EqStrict => {
                format!("{ty}::from(({lhs} == {rhs}) && (({xl}) == ({xr})))")
            }
            _ => format!("{ty}::from(({lhs} != {rhs}) || (({xl}) != ({xr})))"),
        }
    }

    /// X-aware propagating comparison (==, !=, <, <=, >, >=) for 4-state
    /// mode. When either operand has any X bit the result is X (val=0);
    /// otherwise the 2-state comparison. Falls back to 2-state when either
    /// operand lacks a fragment X mask.
    pub(super) fn gen_compare_x(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        lhs: &str,
        rhs: &str,
    ) -> String {
        let ty = self.ty;
        let cmp = match op {
            BinOp::Eq => format!("{lhs} == {rhs}"),
            BinOp::Ne => format!("{lhs} != {rhs}"),
            BinOp::Lt => format!("{lhs} < {rhs}"),
            BinOp::Le => format!("{lhs} <= {rhs}"),
            BinOp::Gt => format!("{lhs} > {rhs}"),
            BinOp::Ge => format!("{lhs} >= {rhs}"),
            _ => unreachable!("not a propagating comparison: {op:?}"),
        };
        let (Some(xl), Some(xr)) = (self.fragment_x(l), self.fragment_x(r)) else {
            return format!("{ty}::from({cmp})");
        };
        format!("{ty}::from(((({xl}) | ({xr})) == 0) && ({cmp}))")
    }

    /// X-extension mask: bits at or above `narrow` up to `wide` set to 1.
    /// The kernel reads a narrower operand's missing bits as X, so the
    /// sidecar X mask marks them unknown.
    fn x_extend_mask(&self, narrow: usize, wide: usize) -> String {
        if narrow >= wide || wide > 128 {
            return format!("0{}", self.ty);
        }
        let mask = ((1u128 << wide) - 1) ^ ((1u128 << narrow) - 1);
        format!("{}{}", mask, self.ty)
    }

    /// X-mask for a bitwise operand, X-extended to `target_width` when
    /// the operand is narrower than its sibling.
    pub(super) fn operand_x(&self, e: &Expr, target_width: usize) -> Option<String> {
        let x = self.fragment_x(e)?;
        let w = self.expr_width(e);
        if w < target_width {
            let ext = self.x_extend_mask(w, target_width);
            Some(format!("(({x}) | ({ext}))"))
        } else {
            Some(x)
        }
    }

    /// X-mask for a constant-bound part-select: shift the inner X mask
    /// right by `lsb` and mask to the select width, mirroring `gen_sel`'s
    /// clamping. Returns `None` for dynamic bounds (outside the fragment).
    fn sel_x(&self, e: &Expr, msb: &Expr, lsb: &Expr) -> Option<String> {
        let inner_x = self.fragment_x(e)?;
        let m = self.const_eval(msb)?;
        let l = self.const_eval(lsb)?;
        let bits = if self.ty == "u64" { 64 } else { 128 };
        let w = self.expr_width(e).min(bits).max(1) as u128;
        let m = m.min(w - 1);
        let l = l.min(m);
        let width = m - l + 1;
        let mask = if width >= 128 {
            u128::MAX
        } else {
            (1u128 << width) - 1
        };
        let ty = self.ty;
        Some(format!("((({inner_x}) >> {l}) & {mask}{ty})"))
    }

    /// X-mask for an index read: dispatches to memory-word or bit-select.
    fn idx_x(&self, e: &Expr, i: &Expr) -> Option<String> {
        if self.func_slot_widths.is_none() {
            if let Expr::Sig(sid) = e {
                if super::const_mem::is_const_mem(self.flat, *sid) {
                    return Some(format!("0{}", self.ty));
                }
                if super::const_mem::is_rw_mem(self.flat, *sid) {
                    return self.idx_x_mem(*sid, i);
                }
            }
        }
        self.idx_x_bit(e, i)
    }

    /// X-mask for a word read on a read-write memory: extract the word's
    /// X mask from `self.sig_x[sid]` (element `k` is MSB-first at shift
    /// `(depth - 1 - k) * elem_width`); out-of-range reads return all-X.
    fn idx_x_mem(&self, sid: SigId, i: &Expr) -> Option<String> {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        let mask = super::const_mem::mem_elem_mask(ty, elem_w);
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= depth {
                    Some(mask)
                } else {
                    let shift = (depth - 1 - idx) * elem_w;
                    Some(if shift == 0 {
                        format!("(self.sig_x[{sid}] & {mask})")
                    } else {
                        format!("((self.sig_x[{sid}] >> {shift}) & {mask})")
                    })
                }
            }
            None => {
                let idx_code = self.gen_expr(i);
                Some(format!(
                    "(if ({idx_code}) < {depth}{ty} {{ ((self.sig_x[{sid}] >> (({depth}{ty} - 1 - ({idx_code})) * {elem_w}{ty})) & {mask}) }} else {{ {mask} }})"
                ))
            }
        }
    }

    /// X-mask for a bit-select on a non-memory expression: shift the
    /// inner X mask right by the index; out-of-range reads return 1 (X).
    fn idx_x_bit(&self, e: &Expr, i: &Expr) -> Option<String> {
        let inner_x = self.fragment_x(e)?;
        let ty = self.ty;
        let bits = if ty == "u64" { 64 } else { 128 };
        let width = self.expr_width(e).min(bits).max(1) as u128;
        match self.const_eval(i) {
            Some(idx) => {
                if idx >= width {
                    Some(format!("1{ty}"))
                } else {
                    Some(format!("((({inner_x}) >> {idx}) & 1{ty})"))
                }
            }
            None => {
                let idx_code = self.gen_expr(i);
                Some(format!(
                    "(if ({idx_code}) < {width}{ty} {{ ((({inner_x}) >> ({idx_code})) & 1{ty}) }} else {{ 1{ty} }})"
                ))
            }
        }
    }
}

/// Metavalue mask of a literal: 1-bits where the literal's bits are not
/// known 0/1 (U/X/Z/W/L/H/-). Literals are compile-time known, so their
/// X mask is exact.
fn lit_x_mask(v: &Value) -> u128 {
    let mut mask = 0u128;
    for (b, bit) in v.bits().iter().enumerate().take(128) {
        if !hdl_ir::value::is_known(*bit) {
            mask |= 1u128 << b;
        }
    }
    mask
}

fn emit_sv_methods(out: &mut String, ty: &str) {
    emit_sv_known(out, ty);
    emit_sv_and(out);
    emit_sv_or(out);
    emit_sv_not(out);
}

fn emit_sv_known(out: &mut String, ty: &str) {
    writeln!(out, "    const fn known(v: {ty}) -> Self {{").expect("write to String is infallible");
    writeln!(out, "        Self {{ val: v, x_mask: 0 }}").expect("write to String is infallible");
    writeln!(out, "    }}").expect("write to String is infallible");
    writeln!(out).expect("write to String is infallible");
}

fn emit_sv_and(out: &mut String) {
    writeln!(
        out,
        "    /// 4-state AND: X propagates unless the other operand"
    )
    .expect("write to String is infallible");
    writeln!(
        out,
        "    /// is known 0. `x = (xa|xb) & (va|xa) & (vb|xb)`."
    )
    .expect("write to String is infallible");
    writeln!(out, "    fn and(self, rhs: Self) -> Self {{").expect("write to String is infallible");
    writeln!(
        out,
        "        let x = (self.x_mask | rhs.x_mask) & (self.val | self.x_mask) & (rhs.val | rhs.x_mask);"
    )
    .expect("write to String is infallible");
    writeln!(out, "        let val = self.val & rhs.val & !x;")
        .expect("write to String is infallible");
    writeln!(out, "        Self {{ val, x_mask: x }}").expect("write to String is infallible");
    writeln!(out, "    }}").expect("write to String is infallible");
    writeln!(out).expect("write to String is infallible");
}

fn emit_sv_or(out: &mut String) {
    writeln!(
        out,
        "    /// 4-state OR: X propagates unless the other operand"
    )
    .expect("write to String is infallible");
    writeln!(
        out,
        "    /// is known 1. `x = (xa|xb) & !(va&!xa) & !(vb&!xb)`."
    )
    .expect("write to String is infallible");
    writeln!(out, "    fn or(self, rhs: Self) -> Self {{").expect("write to String is infallible");
    writeln!(
        out,
        "        let x = (self.x_mask | rhs.x_mask) & !(self.val & !self.x_mask) & !(rhs.val & !rhs.x_mask);"
    )
    .expect("write to String is infallible");
    writeln!(out, "        let val = (self.val | rhs.val) & !x;")
        .expect("write to String is infallible");
    writeln!(out, "        Self {{ val, x_mask: x }}").expect("write to String is infallible");
    writeln!(out, "    }}").expect("write to String is infallible");
    writeln!(out).expect("write to String is infallible");
}

fn emit_sv_not(out: &mut String) {
    writeln!(out, "    /// 4-state NOT: X stays X, known bits flip.")
        .expect("write to String is infallible");
    writeln!(out, "    fn not(self) -> Self {{").expect("write to String is infallible");
    writeln!(
        out,
        "        Self {{ val: !self.val & !self.x_mask, x_mask: self.x_mask }}"
    )
    .expect("write to String is infallible");
    writeln!(out, "    }}").expect("write to String is infallible");
}
