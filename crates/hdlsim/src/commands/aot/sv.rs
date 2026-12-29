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
