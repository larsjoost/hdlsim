//! Runtime signal-attribute validation and emission for AOT expressions.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::SigId;

pub(super) fn vector_length(flat: &Flat, sig: SigId, attr: &str) -> Result<usize, String> {
    if attr != "length" {
        return Err(format!("signal attribute '{attr}'"));
    }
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

impl Codegen<'_> {
    pub(super) fn gen_sig_attr(&self, sig: SigId, attr: &str) -> String {
        match vector_length(self.flat, sig, attr) {
            Ok(width) => format!("{width}{}", self.ty),
            Err(reason) => unreachable!("signal attribute rejected by check_caps: {reason}"),
        }
    }
}
