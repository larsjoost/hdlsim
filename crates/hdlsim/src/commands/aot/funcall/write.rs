//! Validation and emission for selective writes to runtime function slots.
//!
//! Literal bit/select bounds must be known and in range. Dynamic indices may
//! be direct slots or slot/literal add/sub expressions. Every accepted masked
//! result range and selection width fits the target. Indexed minus-selects
//! also guard underflow, matching the interpreter's null-range no-op.

use super::super::codegen::Codegen;
use hdl_ir::elab::FlatFunc;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexOp {
    Direct,
    Add,
    Sub,
    LiteralSub,
}

struct IndexKey {
    slot: SigId,
    op: IndexOp,
    literal: u128,
    literal_width: usize,
}

impl IndexKey {
    fn same_expression(&self, other: &Self) -> bool {
        self.slot == other.slot
            && self.op == other.op
            && self.literal == other.literal
            && self.literal_width == other.literal_width
    }
}

#[derive(Clone, Copy)]
struct DynamicWrite {
    index_slot: usize,
    base_mask: u128,
    width: u128,
    minus_span: Option<u128>,
}

enum SelWrite {
    Literal { offset: u128, width: u128 },
    Dynamic(DynamicWrite),
}

/// Check a literal or range-proven dynamic part-select write.
pub(super) fn partial_sel_ok(
    e: &Expr,
    msb: &Expr,
    lsb: &Expr,
    f: &FlatFunc,
    written: &[bool],
) -> bool {
    let Some(slot) = partial_slot(e, f, written) else {
        return false;
    };
    let Some(write) = sel_write(msb, lsb, &f.slots, f.slots[slot]) else {
        return false;
    };
    match write {
        SelWrite::Literal { .. } => true,
        SelWrite::Dynamic(write) => written[write.index_slot],
    }
}

/// Check a literal or range-proven dynamic bit-select write.
pub(super) fn partial_idx_ok(e: &Expr, index: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    let Some(slot) = partial_slot(e, f, written) else {
        return false;
    };
    if literal_bound(index).is_some_and(|index| index < f.slots[slot] as u128) {
        return true;
    }
    let Some((index_slot, _)) = dynamic_index_fit(index, &f.slots, f.slots[slot], 1) else {
        return false;
    };
    written[index_slot]
}

/// Emit a literal or range-proven dynamic part-select write.
pub(in super::super) fn slot_sel(
    cg: &mut Codegen,
    e: &Expr,
    msb: &Expr,
    lsb: &Expr,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    let Expr::Sig(slot) = e else {
        return false;
    };
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let target = *slot as usize;
    let Some(target_width) = widths.get(target) else {
        return false;
    };
    let Some(write) = sel_write(msb, lsb, &widths, *target_width) else {
        return false;
    };
    match write {
        SelWrite::Literal { offset, width } => {
            emit_slot_write(cg, *slot, offset, width, rhs_code, nba, pad)
        }
        SelWrite::Dynamic(write) => {
            let index = if write.minus_span.is_some() { msb } else { lsb };
            emit_dynamic_slot_write(cg, *slot, index, write, rhs_code, nba, pad)
        }
    }
}

/// Emit a literal or range-proven dynamic bit-select write.
pub(in super::super) fn slot_idx(
    cg: &mut Codegen,
    e: &Expr,
    index: &Expr,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    let Expr::Sig(slot) = e else {
        return false;
    };
    if let Some(index) = literal_bound(index) {
        return emit_slot_write(cg, *slot, index, 1, rhs_code, nba, pad);
    }
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let target = *slot as usize;
    let Some(target_width) = widths.get(target) else {
        return false;
    };
    let Some((index_slot, base_mask)) = dynamic_index_fit(index, &widths, *target_width, 1) else {
        return false;
    };
    let write = DynamicWrite {
        index_slot,
        base_mask,
        width: 1,
        minus_span: None,
    };
    emit_dynamic_slot_write(cg, *slot, index, write, rhs_code, nba, pad)
}

fn sel_write(msb: &Expr, lsb: &Expr, widths: &[usize], target_width: usize) -> Option<SelWrite> {
    if let (Some(msb), Some(lsb)) = (literal_bound(msb), literal_bound(lsb)) {
        let width = msb.checked_sub(lsb)?.checked_add(1)?;
        if !lsb
            .checked_add(width)
            .is_some_and(|end| end <= target_width as u128)
        {
            return None;
        }
        return Some(SelWrite::Literal { offset: lsb, width });
    }
    let (index, width, minus_span) = indexed_sel_width(msb, lsb)?;
    let (index_slot, base_mask) = dynamic_index_fit(index, widths, target_width, width)?;
    Some(SelWrite::Dynamic(DynamicWrite {
        index_slot,
        base_mask,
        width,
        minus_span,
    }))
}

fn indexed_sel_width<'a>(msb: &'a Expr, lsb: &'a Expr) -> Option<(&'a Expr, u128, Option<u128>)> {
    plus_sel_width(msb, lsb).or_else(|| minus_sel_width(msb, lsb))
}

fn plus_sel_width<'a>(msb: &'a Expr, lsb: &'a Expr) -> Option<(&'a Expr, u128, Option<u128>)> {
    let Expr::Bin {
        op: BinOp::Add,
        l,
        r,
    } = msb
    else {
        return None;
    };
    let base = index_key(lsb)?;
    let msb_base = index_key(l.as_ref())?;
    if !base.same_expression(&msb_base) {
        return None;
    }
    let width = span_width(r.as_ref())?;
    Some((lsb, width, None))
}

fn minus_sel_width<'a>(msb: &'a Expr, lsb: &'a Expr) -> Option<(&'a Expr, u128, Option<u128>)> {
    let Expr::Bin {
        op: BinOp::Sub,
        l,
        r,
    } = lsb
    else {
        return None;
    };
    let base = index_key(msb)?;
    let lsb_base = index_key(l.as_ref())?;
    if !base.same_expression(&lsb_base) {
        return None;
    }
    let width = span_width(r.as_ref())?;
    Some((msb, width, Some(width.checked_sub(1)?)))
}

fn span_width(expr: &Expr) -> Option<u128> {
    let Expr::Bin {
        op: BinOp::Sub,
        l: width,
        r: one,
    } = expr
    else {
        return None;
    };
    let width = literal_bound(width)?;
    if width == 0 || literal_bound(one) != Some(1) {
        return None;
    }
    Some(width)
}

fn partial_slot(e: &Expr, f: &FlatFunc, written: &[bool]) -> Option<usize> {
    let Expr::Sig(slot) = e else {
        return None;
    };
    let slot = *slot as usize;
    (slot < f.slots.len() && written[slot]).then_some(slot)
}

fn literal_bound(expr: &Expr) -> Option<u128> {
    literal_key(expr).map(|(value, _)| value)
}

fn literal_key(expr: &Expr) -> Option<(u128, usize)> {
    let Expr::Lit(value) = expr else {
        return None;
    };
    if !value.is_known() || value.real || value.width() > 64 {
        return None;
    }
    Some((u128::from(value.to_u64()?), value.width()))
}

fn index_key(expr: &Expr) -> Option<IndexKey> {
    match expr {
        Expr::Sig(slot) => Some(IndexKey {
            slot: *slot,
            op: IndexOp::Direct,
            literal: 0,
            literal_width: 0,
        }),
        Expr::Bin { op, l, r } => {
            let (op, slot, literal_expr) = match op {
                BinOp::Add => match (l.as_ref(), r.as_ref()) {
                    (Expr::Sig(slot), literal) | (literal, Expr::Sig(slot)) => {
                        (IndexOp::Add, *slot, literal)
                    }
                    _ => return None,
                },
                BinOp::Sub => match (l.as_ref(), r.as_ref()) {
                    (Expr::Sig(slot), literal) => (IndexOp::Sub, *slot, literal),
                    (literal, Expr::Sig(slot)) => (IndexOp::LiteralSub, *slot, literal),
                    _ => return None,
                },
                _ => return None,
            };
            let (literal, literal_width) = literal_key(literal_expr)?;
            Some(IndexKey {
                slot,
                op,
                literal,
                literal_width,
            })
        }
        _ => None,
    }
}

fn dynamic_index_fit(
    index: &Expr,
    widths: &[usize],
    target_width: usize,
    select_width: u128,
) -> Option<(usize, u128)> {
    let key = index_key(index)?;
    let index_slot = key.slot as usize;
    let _ = widths.get(index_slot)?;
    let index_width = super::func_expr_width(index, widths, None);
    if index_width == 0 || select_width == 0 {
        return None;
    }
    let shift = u32::try_from(index_width).ok()?;
    let range = 1u128.checked_shl(shift)?;
    let base_mask = range - 1;
    base_mask
        .checked_add(select_width)
        .is_some_and(|end| end <= target_width as u128)
        .then_some((index_slot, base_mask))
}

fn emit_slot_write(
    cg: &mut Codegen,
    slot: SigId,
    offset: u128,
    width: u128,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    if nba {
        return false;
    }
    let Some(names) = cg.func_slot_names.clone() else {
        return false;
    };
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let index = slot as usize;
    let (Some(name), Some(slot_width)) = (names.get(index), widths.get(index)) else {
        return false;
    };
    if offset
        .checked_add(width)
        .is_none_or(|end| end > *slot_width as u128)
    {
        return false;
    }
    let ty = cg.ty;
    let mask = (1u128 << width) - 1;
    let shifted_mask = mask << offset;
    writeln!(
        cg.out,
        "{pad}{name} = ({name} & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {offset});"
    )
    .expect("write to String is infallible");
    true
}

fn emit_dynamic_slot_write(
    cg: &mut Codegen,
    slot: SigId,
    index: &Expr,
    write: DynamicWrite,
    rhs_code: &str,
    nba: bool,
    pad: &str,
) -> bool {
    let DynamicWrite {
        base_mask,
        minus_span,
        ..
    } = write;
    if nba {
        return false;
    }
    let Some((name, index_code, select_mask)) = dynamic_write_code(cg, slot, index, write) else {
        return false;
    };
    let ty = cg.ty;
    let rhs = if minus_span.is_some() {
        writeln!(cg.out, "{pad}let dynamic_rhs = {rhs_code};")
            .expect("write to String is infallible");
        "dynamic_rhs"
    } else {
        rhs_code
    };
    writeln!(
        cg.out,
        "{pad}let idx: {ty} = ({index_code} & {base_mask}{ty});"
    )
    .expect("write to String is infallible");
    let write_pad = emit_minus_guard(cg, minus_span, pad);
    writeln!(
        cg.out,
        "{write_pad}{name} = ({name} & !({select_mask}{ty} << idx)) | (({rhs} & {select_mask}{ty}) << idx);"
    )
    .expect("write to String is infallible");
    if minus_span.is_some() {
        writeln!(cg.out, "{pad}}}").expect("write to String is infallible");
    }
    true
}

fn dynamic_write_code(
    cg: &Codegen,
    slot: SigId,
    index: &Expr,
    write: DynamicWrite,
) -> Option<(String, String, u128)> {
    let names = cg.func_slot_names.clone()?;
    let name = names.get(slot as usize)?.clone();
    let index_code = cg.gen_expr(index);
    let width_shift = u32::try_from(write.width).ok()?;
    let select_mask = 1u128
        .checked_shl(width_shift)
        .and_then(|mask| mask.checked_sub(1))?;
    Some((name, index_code, select_mask))
}

fn emit_minus_guard(cg: &mut Codegen, minus_span: Option<u128>, pad: &str) -> String {
    let Some(span) = minus_span else {
        return pad.to_string();
    };
    let ty = cg.ty;
    writeln!(cg.out, "{pad}if idx >= {span}{ty} {{").expect("write to String is infallible");
    let inner = format!("{pad}    ");
    writeln!(cg.out, "{inner}let idx = idx - {span}{ty};").expect("write to String is infallible");
    inner
}
