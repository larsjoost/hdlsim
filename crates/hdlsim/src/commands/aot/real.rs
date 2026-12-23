//! Capability guards for real-typed signals.

use hdl_ir::elab::Flat;
use hdl_ir::SigKind;

pub(super) fn check(flat: &Flat) -> Result<(), String> {
    if let Some(signal) = flat
        .signals
        .iter()
        .find(|signal| signal.kind == SigKind::Real)
    {
        return Err(format!("real signal '{}'", signal.name));
    }
    Ok(())
}
