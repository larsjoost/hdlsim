//! Constant-width analysis and runtime code generation for bit selects.

use super::codegen::Codegen;
use super::expr::{const_eval, expr_width};
use hdl_ir::elab::Flat;
use hdl_ir::value::UnOp;
use hdl_ir::Expr;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(super) fn select_width(flat: &Flat, e: &Expr, msb: &Expr, lsb: &Expr) -> Option<usize> {
    if contains_runtime_select(e) {
        return None;
    }
    let inner_width = match e {
        Expr::Idx { e: idx_e, .. } => match &**idx_e {
            Expr::Sig(sid) if super::const_mem::is_wide_const_mem(flat, *sid) => {
                flat.signals[*sid as usize].width.max(1)
            }
            _ => expr_width(flat, e),
        },
        // A wide signal's own expr width reads 1 (it fits no single word),
        // but a part-select of it has a real, representable width.
        Expr::Sig(sid) if super::wide::is_wide(flat, *sid) => {
            flat.signals[*sid as usize].width.max(1)
        }
        Expr::Call { name, args, .. }
            if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 =>
        {
            match &args[2] {
                Expr::Lit(wv) => super::codegen::value_to_u128(wv).max(1) as usize,
                _ => expr_width(flat, e),
            }
        }
        _ => expr_width(flat, e),
    };
    if inner_width == 0 {
        return None;
    }
    let distance = match (const_eval(msb), const_eval(lsb)) {
        (Some(m), Some(l)) => {
            if m < l {
                return None;
            }
            i128::try_from(m - l).ok()?
        }
        _ => linear_difference(msb, lsb)?,
    };
    let width = usize::try_from(distance.checked_add(1)?).ok()?;
    (width > 0 && width <= inner_width && width <= 128).then_some(width)
}

/// Validate select bounds for the AOT capability check. Dynamic selects
/// (non-constant msb or lsb) are handled at runtime by hdl_sel/hdl_sel_write
/// with clamping, so only constant selects need bounds validation here.
/// Position out-of-range constant selects are not rejected: the static
/// codegen path clamps them exactly like the kernel's Value::slice.
pub(super) fn check_sel_bounds(
    flat: &Flat,
    e: &Expr,
    msb: &Expr,
    lsb: &Expr,
) -> Result<(), String> {
    if let (Some(m), Some(l)) = (const_eval(msb), const_eval(lsb)) {
        if m < l {
            return Err("reversed select range".into());
        }
        let inner_width = expr_width(flat, e);
        if inner_width > 0 && (m - l + 1) > inner_width as u128 {
            return Err("constant select out of bounds".into());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Linear {
    constant: i128,
    terms: BTreeMap<String, i128>,
}

impl Linear {
    fn atom(e: &Expr) -> Self {
        let mut terms = BTreeMap::new();
        terms.insert(format!("{e:?}"), 1);
        Self { constant: 0, terms }
    }

    fn scaled(&self, factor: i128) -> Option<Self> {
        let mut out = Self {
            constant: self.constant.checked_mul(factor)?,
            terms: BTreeMap::new(),
        };
        for (key, value) in &self.terms {
            out.terms.insert(key.clone(), value.checked_mul(factor)?);
        }
        Some(out)
    }

    fn add(&self, other: &Self, factor: i128) -> Option<Self> {
        let mut out = self.scaled(1)?;
        out.constant = out
            .constant
            .checked_add(other.constant.checked_mul(factor)?)?;
        for (key, value) in &other.terms {
            let scaled = value.checked_mul(factor)?;
            let entry = out.terms.entry(key.clone()).or_insert(0);
            *entry = entry.checked_add(scaled)?;
        }
        Some(out)
    }
}

fn linearize(e: &Expr) -> Option<Linear> {
    if let Some(value) = const_eval(e) {
        return Some(Linear {
            constant: i128::try_from(value).ok()?,
            terms: BTreeMap::new(),
        });
    }
    match e {
        Expr::Signed(e) => linearize(e),
        Expr::Un { op: UnOp::Neg, e } => linearize(e)?.scaled(-1),
        Expr::Un { op: UnOp::Pos, e } => linearize(e),
        Expr::Bin {
            op: hdl_ir::value::BinOp::Add,
            l,
            r,
        } => linearize(l)?.add(&linearize(r)?, 1),
        Expr::Bin {
            op: hdl_ir::value::BinOp::Sub,
            l,
            r,
        } => linearize(l)?.add(&linearize(r)?, -1),
        _ => Some(Linear::atom(e)),
    }
}

fn linear_difference(msb: &Expr, lsb: &Expr) -> Option<i128> {
    let difference = linearize(msb)?.add(&linearize(lsb)?, -1)?;
    difference
        .terms
        .values()
        .all(|value| *value == 0)
        .then_some(difference.constant)
}

fn contains_runtime_select(e: &Expr) -> bool {
    match e {
        Expr::Sel { e, msb, lsb } => {
            const_eval(msb).is_none()
                || const_eval(lsb).is_none()
                || contains_runtime_select(e)
                || contains_runtime_select(msb)
                || contains_runtime_select(lsb)
        }
        Expr::Signed(e)
        | Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::ToInt(e)
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e) => contains_runtime_select(e),
        Expr::Resize { e, .. } => contains_runtime_select(e),
        Expr::Bin { l, r, .. } => contains_runtime_select(l) || contains_runtime_select(r),
        Expr::Cond { c, t, e } => {
            contains_runtime_select(c) || contains_runtime_select(t) || contains_runtime_select(e)
        }
        Expr::Concat(parts) => parts.iter().any(contains_runtime_select),
        Expr::Idx { e, i } => contains_runtime_select(e) || contains_runtime_select(i),
        Expr::Replicate { count, e } => {
            contains_runtime_select(count) || contains_runtime_select(e)
        }
        _ => false,
    }
}

impl Codegen<'_> {
    pub(super) fn emit_dynamic_sel_helper(&mut self) {
        if !self.uses_dynamic_sel.get() {
            return;
        }
        let ty = self.ty;
        let bits = if ty == "u64" { 64 } else { 128 };
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "    fn hdl_sel(&self, inner: {ty}, msb: {ty}, lsb: {ty}, inner_width: {ty}) -> {ty} {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let max_idx = (inner_width as u128).saturating_sub(1);"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let m = (msb as u128).min(max_idx) as u32;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let l = (lsb as u128).min(m as u128) as u32;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let len = m - l + 1;").expect("write to String is infallible");
        writeln!(
            self.out,
            "        let shifted = inner.checked_shr(l).unwrap_or(0{ty});"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let mask = if len >= {bits} {{ {ty}::MAX }} else {{ (1{ty} << len) - 1 }};"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        shifted & mask").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    pub(super) fn emit_dynamic_sel_write_helper(&mut self) {
        if !self.uses_dynamic_sel_write.get() {
            return;
        }
        let ty = self.ty;
        let bits = if ty == "u64" { 64 } else { 128 };
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "    fn hdl_sel_write(&self, old: {ty}, rhs: {ty}, msb: {ty}, lsb: {ty}, inner_width: usize) -> Option<{ty}> {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let msb_raw = msb as u128;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let lsb_raw = lsb as u128;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        if msb_raw >= lsb_raw && lsb_raw >= inner_width as u128 {{ return None; }}"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let max_idx = inner_width.saturating_sub(1) as u128;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let m = msb_raw.min(max_idx) as u32;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let l = lsb_raw.min(m as u128) as u32;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let len = m - l + 1;").expect("write to String is infallible");
        writeln!(
            self.out,
            "        let mask = if len >= {bits} {{ {ty}::MAX }} else {{ (1{ty} << len) - 1 }};"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let shifted_mask = mask << l;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        Some((old & !shifted_mask) | ((rhs & mask) << l))"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }
}
