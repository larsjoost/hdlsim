//! Runtime signal-attribute validation and emission for AOT expressions.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::SigId;

pub(super) fn vector_attr(flat: &Flat, sig: SigId, attr: &str) -> Result<usize, String> {
    match attr {
        "length" => vector_length(flat, sig),
        "high" | "low" => vector_bound(flat, sig, attr),
        _ => Err(format!("signal attribute '{attr}'")),
    }
}

fn vector_length(flat: &Flat, sig: SigId) -> Result<usize, String> {
    let signal = flat
        .signals
        .get(sig as usize)
        .ok_or_else(|| "signal attribute id".to_string())?;
    let element_width_is_one = signal
        .dims
        .first()
        .is_none_or(|(_, count)| *count == signal.width);
    if signal.mem.is_some() || signal.dims.len() > 1 || !element_width_is_one {
        return Err("signal length attribute on non-vector".into());
    }
    Ok(signal.width)
}

fn vector_bound(flat: &Flat, sig: SigId, attr: &str) -> Result<usize, String> {
    let signal = flat
        .signals
        .get(sig as usize)
        .ok_or_else(|| "signal attribute id".to_string())?;
    if signal.mem.is_some() || signal.dims.len() != 1 {
        return Err("signal bound attribute on unproven vector".into());
    }
    let Some(&(low, count)) = signal.dims.first() else {
        return Err("signal bound attribute on unproven vector".into());
    };
    if low != 0 || count == 0 || count != signal.width {
        return Err("signal bound attribute on unproven vector".into());
    }
    Ok(if attr == "high" {
        count.saturating_sub(1)
    } else {
        0
    })
}

impl Codegen<'_> {
    pub(super) fn gen_sig_attr(&self, sig: SigId, attr: &str) -> String {
        // In function-body context the attribute reads a frame slot, not
        // a flat signal: flat frame slots are 0-based, so 'low is 0,
        // 'length is the slot width, 'high is width-1 — all compile-time
        // constants from the slot table.
        if let Some(widths) = &self.func_slot_widths {
            let idx = sig as usize;
            let width = widths.get(idx).copied().unwrap_or(0);
            let value = match attr {
                "length" => width,
                "low" => 0,
                "high" => width.saturating_sub(1),
                _ => unreachable!("slot attribute rejected by check_caps: {attr}"),
            };
            return format!("{value}{}", self.ty);
        }
        match vector_attr(self.flat, sig, attr) {
            Ok(value) => format!("{value}{}", self.ty),
            Err(reason) => unreachable!("signal attribute rejected by check_caps: {reason}"),
        }
    }
}
