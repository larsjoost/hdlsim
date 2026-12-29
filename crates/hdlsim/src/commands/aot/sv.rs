//! 4-state `Sv { val, x_mask }` struct emission (Goal B Phase 5 foundation).
//!
//! The struct is defined in generated code when `--aot-4state` is armed,
//! but not yet used — signal storage and operations remain 2-state.
//! Subsequent phases convert storage and operations incrementally.

use super::codegen::Codegen;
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
