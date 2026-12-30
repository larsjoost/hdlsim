//! Sv struct method emission for 4-state mode.

use std::fmt::Write as _;

pub(super) fn emit_sv_methods(out: &mut String, ty: &str) {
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
