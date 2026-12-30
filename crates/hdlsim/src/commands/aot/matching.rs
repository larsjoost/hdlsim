//! VHDL matching-operator validation and comparison emission.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, V0, V1, VDASH};
use hdl_ir::{Expr, Value};

pub(super) fn check_eq(flat: &Flat, l: &Expr, r: &Expr) -> Result<(), String> {
    let four_state = crate::commands::run_options().aot_4state;
    if let (Expr::Lit(a), Expr::Lit(b)) = (l, r) {
        return if a.real || b.real {
            Err("matching equality on real literals".into())
        } else {
            Ok(())
        };
    }
    let right_width = match r {
        Expr::Lit(choice) => {
            if choice.real {
                return Err("matching equality on a real choice".into());
            }
            if !four_state && !supported_choice(choice) {
                return Err("matching equality metavalue choice".into());
            }
            choice.width()
        }
        _ if four_state => super::expr::expr_width(flat, r).max(1),
        _ => return Err("matching equality runtime choice".into()),
    };
    let left_width = super::expr::expr_width(flat, l).max(1);
    if left_width.max(right_width) > 128 {
        return Err("wide matching equality".into());
    }
    if !four_state && contains_meta(flat, l) {
        return Err("matching equality metavalue operand".into());
    }
    Ok(())
}

fn check_rel(flat: &Flat, l: &Expr, r: &Expr) -> Result<(), String> {
    let four_state = crate::commands::run_options().aot_4state;
    let right_width = match r {
        Expr::Lit(choice) => {
            if choice.real || matches!(l, Expr::Lit(v) if v.real) {
                return Err("matching relational on real literals".into());
            }
            if !four_state && !known_bits(choice) {
                return Err("matching relational metavalue choice".into());
            }
            choice.width()
        }
        _ if four_state => super::expr::expr_width(flat, r).max(1),
        _ => return Err("matching relational runtime choice".into()),
    };
    let width = super::expr::expr_width(flat, l)
        .max(1)
        .max(right_width)
        .max(1);
    if width > 128 {
        return Err("wide matching relational".into());
    }
    if !four_state && contains_meta(flat, l) {
        return Err("matching relational metavalue operand".into());
    }
    Ok(())
}

fn known_literal_left(l: &Expr, r: &Expr) -> bool {
    matches!(l, Expr::Lit(value) if !value.real && !value.has_meta()) && !matches!(r, Expr::Lit(_))
}

fn known_rel_literal_left(l: &Expr, r: &Expr) -> bool {
    matches!(l, Expr::Lit(value) if !value.real && !value.has_meta()) && !matches!(r, Expr::Lit(_))
}

fn invert_rel(op: BinOp) -> BinOp {
    match op {
        BinOp::LtM => BinOp::GtM,
        BinOp::LeM => BinOp::GeM,
        BinOp::GtM => BinOp::LtM,
        BinOp::GeM => BinOp::LeM,
        _ => unreachable!("matching relational operator required"),
    }
}

pub(super) fn check_bin(flat: &Flat, op: BinOp, l: &Expr, r: &Expr) -> Result<(), String> {
    match op {
        BinOp::EqM | BinOp::NeM if known_literal_left(l, r) => check_eq(flat, r, l)?,
        BinOp::EqM | BinOp::NeM => check_eq(flat, l, r)?,
        BinOp::LtM | BinOp::LeM | BinOp::GtM | BinOp::GeM if known_rel_literal_left(l, r) => {
            check_rel(flat, r, l)?;
        }
        BinOp::LtM | BinOp::LeM | BinOp::GtM | BinOp::GeM => check_rel(flat, l, r)?,
        _ => return Err(format!("binop '{op:?}'")),
    }
    super::check::check_expr(flat, l)?;
    super::check::check_expr(flat, r)
}

pub(super) fn check_const(op: BinOp) -> Result<(), String> {
    if matches!(
        op,
        BinOp::EqM | BinOp::NeM | BinOp::LtM | BinOp::LeM | BinOp::GtM | BinOp::GeM
    ) {
        Err("matching operator in constant index/count".into())
    } else {
        Ok(())
    }
}

pub(super) fn check_const_bin(op: BinOp, l: &Expr, r: &Expr) -> Result<(), String> {
    check_const(op)?;
    super::check::check_const_expr(l)?;
    super::check::check_const_expr(r)
}

fn supported_choice(value: &Value) -> bool {
    (0..value.width()).all(|i| matches!(value.bit(i), V0 | V1 | VDASH))
}

fn known_bits(value: &Value) -> bool {
    (0..value.width()).all(|i| matches!(value.bit(i), V0 | V1))
}

fn contains_meta(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Lit(v) => v.has_meta(),
        Expr::Sig(sig) => flat
            .signals
            .get(*sig as usize)
            .and_then(|s| s.init.as_ref())
            .is_some_and(Value::has_meta),
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. } => contains_meta(flat, e),
        Expr::Bin { l, r, .. } => contains_meta(flat, l) || contains_meta(flat, r),
        Expr::Cond { c, t, e } => {
            contains_meta(flat, c) || contains_meta(flat, t) || contains_meta(flat, e)
        }
        Expr::Concat(parts) | Expr::Call { args: parts, .. } => {
            parts.iter().any(|p| contains_meta(flat, p))
        }
        Expr::Sel { e, msb, lsb } => {
            contains_meta(flat, e) || contains_meta(flat, msb) || contains_meta(flat, lsb)
        }
        Expr::Idx { e, i } => contains_meta(flat, e) || contains_meta(flat, i),
        Expr::Replicate { count, e } => contains_meta(flat, count) || contains_meta(flat, e),
        _ => false,
    }
}

impl Codegen<'_> {
    pub(super) fn gen_matching_eq(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        if known_literal_left(l, r) {
            return self.gen_matching_eq(op, r, l);
        }
        let ty = self.ty;
        if let (Expr::Lit(a), Expr::Lit(b)) = (l, r) {
            let equal = a.matches_case(b);
            let result = if op == BinOp::NeM { !equal } else { equal };
            return format!("{}{ty}", u128::from(result));
        }
        let Expr::Lit(choice) = r else {
            if self.aot_4state() {
                return self.gen_matching_eq_runtime(op, l, r);
            }
            unreachable!("matching equality choice rejected by check_caps")
        };
        let width = self.expr_width(l).max(1).max(choice.width()).max(1);
        if width > choice.width() && choice.has_meta() {
            let result = if op == BinOp::NeM { 1 } else { 0 };
            return format!("{{ let _ = {}; {result}{ty} }}", self.gen_expr(l));
        }
        let (value, care) = literal_mask(choice, width);
        let signed = self.expr_signed(l);
        let left = self.gen_resize(l, width, signed);
        let xor = format!("(({left}) ^ {value}{ty})");
        let x_left = if self.aot_4state() {
            self.operand_x(l, width).unwrap_or_else(|| format!("0{ty}"))
        } else {
            format!("0{ty}")
        };
        let masked = format!("(({xor}) & {care}{ty} & !({x_left}))");
        let cmp = if op == BinOp::NeM { "!=" } else { "==" };
        format!("{ty}::from(({masked}) {cmp} 0{ty})")
    }

    /// Two-sided matching equality for runtime choices (both operands are
    /// signals/expressions). Each bit matches when either X mask is set
    /// (wildcard) or the value bits are equal. 4-state mode only.
    fn gen_matching_eq_runtime(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let ty = self.ty;
        let width = self.expr_width(l).max(1).max(self.expr_width(r).max(1));
        let mask = if width >= 128 {
            format!("{ty}::MAX")
        } else if ty == "u64" {
            format!("{}u64", (1u128 << width) - 1)
        } else {
            format!("{}u128", (1u128 << width) - 1)
        };
        let l_signed = self.expr_signed(l);
        let r_signed = self.expr_signed(r);
        let vl = self.gen_resize(l, width, l_signed);
        let vr = self.gen_resize(r, width, r_signed);
        let xl = self.operand_x(l, width).unwrap_or_else(|| format!("0{ty}"));
        let xr = self.operand_x(r, width).unwrap_or_else(|| format!("0{ty}"));
        let xor = format!("(({vl}) ^ ({vr}))");
        let wild = format!("((({xl}) | ({xr})) | !({xor}))");
        let masked = format!("(({wild}) & {mask})");
        let cmp = if op == BinOp::NeM { "!=" } else { "==" };
        format!("{ty}::from(({masked}) {cmp} {mask})")
    }

    pub(super) fn gen_matching_rel(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        if known_rel_literal_left(l, r) {
            return self.gen_matching_rel(invert_rel(op), r, l);
        }
        let ty = self.ty;
        let Expr::Lit(choice) = r else {
            unreachable!("matching relational choice rejected by check_caps")
        };
        let width = self.expr_width(l).max(1).max(choice.width()).max(1);
        let left_signed = self.expr_signed(l);
        let right_signed = self.expr_signed(r);
        let left = format!("(({}) as u64)", self.gen_resize(l, width, left_signed));
        let right = format!("(({}) as u64)", self.gen_resize(r, width, right_signed));
        let cmp = match op {
            BinOp::LtM => "<",
            BinOp::LeM => "<=",
            BinOp::GtM => ">",
            BinOp::GeM => ">=",
            _ => unreachable!("matching relational operator rejected by check_caps"),
        };
        format!("{ty}::from(({left}) {cmp} ({right}))")
    }
}

fn literal_mask(choice: &Value, width: usize) -> (u128, u128) {
    let mut value = 0u128;
    let mut care = 0u128;
    for i in 0..width {
        let bit = if i < choice.width() {
            choice.bit(i)
        } else {
            V0
        };
        match bit {
            V0 => care |= 1u128 << i,
            V1 => {
                value |= 1u128 << i;
                care |= 1u128 << i;
            }
            _ => {}
        }
    }
    (value, care)
}
