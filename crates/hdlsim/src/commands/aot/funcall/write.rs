//! Validation and emission for selective writes to runtime function slots.
//!
//! Literal bit/select bounds must be known and in range. Dynamic bit-select
//! indices are limited to direct, initialized slots whose complete masked
//! index range fits the target, so emission needs no runtime bounds branch.

use super::super::codegen::Codegen;
use hdl_ir::elab::FlatFunc;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

/// Check a literal part-select write to an initialized function slot.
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
    let (Some(msb), Some(lsb)) = (literal_bound(msb), literal_bound(lsb)) else {
        return false;
    };
    let Some(width) = msb
        .checked_sub(lsb)
        .and_then(|distance| distance.checked_add(1))
    else {
        return false;
    };
    lsb.checked_add(width)
        .is_some_and(|end| end <= f.slots[slot] as u128)
}

/// Check a literal or range-proven dynamic bit-select write.
pub(super) fn partial_idx_ok(e: &Expr, index: &Expr, f: &FlatFunc, written: &[bool]) -> bool {
    let Some(slot) = partial_slot(e, f, written) else {
        return false;
    };
    if literal_bound(index).is_some_and(|index| index < f.slots[slot] as u128) {
        return true;
    }
    let Some((index_slot, _)) = dynamic_index_fit(index, &f.slots, f.slots[slot]) else {
        return false;
    };
    written[index_slot]
}

/// Emit a literal part-select write in function-body context.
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
    let (Some(msb), Some(lsb)) = (literal_bound(msb), literal_bound(lsb)) else {
        return false;
    };
    let Some(width) = msb
        .checked_sub(lsb)
        .and_then(|distance| distance.checked_add(1))
    else {
        return false;
    };
    emit_slot_write(cg, *slot, lsb, width, rhs_code, nba, pad)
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
    emit_dynamic_slot_idx(cg, *slot, index, rhs_code, nba, pad)
}

fn partial_slot(e: &Expr, f: &FlatFunc, written: &[bool]) -> Option<usize> {
    let Expr::Sig(slot) = e else {
        return None;
    };
    let slot = *slot as usize;
    (slot < f.slots.len() && written[slot]).then_some(slot)
}

fn literal_bound(expr: &Expr) -> Option<u128> {
    let Expr::Lit(value) = expr else {
        return None;
    };
    if !value.is_known() || value.real || value.width() > 64 {
        return None;
    }
    value.to_u64().map(u128::from)
}

fn dynamic_index_fit(index: &Expr, widths: &[usize], target_width: usize) -> Option<(usize, u128)> {
    let Expr::Sig(slot) = index else {
        return None;
    };
    let index_slot = *slot as usize;
    let index_width = *widths.get(index_slot)?;
    if index_width == 0 {
        return None;
    }
    let shift = u32::try_from(index_width).ok()?;
    let range = 1u128.checked_shl(shift)?;
    (range <= target_width as u128).then_some((index_slot, range - 1))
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

fn emit_dynamic_slot_idx(
    cg: &mut Codegen,
    slot: SigId,
    index: &Expr,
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
    let target = slot as usize;
    let (Some(name), Some(slot_width)) = (names.get(target), widths.get(target)) else {
        return false;
    };
    let Some((index_slot, mask)) = dynamic_index_fit(index, &widths, *slot_width) else {
        return false;
    };
    let Some(index_name) = names.get(index_slot) else {
        return false;
    };
    let ty = cg.ty;
    writeln!(cg.out, "{pad}let idx: {ty} = ({index_name} & {mask}{ty});")
        .expect("write to String is infallible");
    writeln!(
        cg.out,
        "{pad}{name} = ({name} & !({ty}::from(1u8) << idx)) | (({rhs_code} & 1{ty}) << idx);"
    )
    .expect("write to String is infallible");
    true
}
