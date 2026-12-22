//! Verilog resolved-net bit resolution for the `$resolve_*` builtin calls
//! (`wand`, `wor`, `tri`): driver strength arbitration. Extracted from
//! `eval_call.rs` (which owns the call routing, not the resolution rules).

use hdl_ir::value::{is_xz, Value, V0, V1, VX, VZ};

/// Resolve one bit of a Verilog resolved net from its driver values
/// (`$resolve_wand`/`$resolve_wor`/`$resolve_tri`). `vals` = driver values
/// followed by the pull/idle value as the last argument; z driver bits do
/// not participate, an x-ish driver bit yields x unless a stronger 0/1
/// dominates (wand: 0 wins, wor: 1 wins), and with no participating driver
/// the idle bit applies. `tri` yields x on driver conflict.
pub(super) fn resolve_net(name: &str, vals: &[Value]) -> Value {
    let (drivers, idle) = match vals.split_last() {
        Some((d, rest)) => (rest, d.clone()),
        None => (&[][..], Value::from_bit(VZ)),
    };
    // The idle value is the last argument and carries the net's declared
    // width (the lowerer builds it so), so the result width matches the
    // target exactly — a Call result is not resized by the assign path.
    let w = idle.width().max(1);
    let idle = idle.resize(w);
    let drivers: Vec<Value> = drivers.iter().map(|d| d.resize(w)).collect();
    let mut bits = vec![VZ; w];
    for (i, bit) in bits.iter_mut().enumerate() {
        let ds: Vec<u8> = drivers
            .iter()
            .map(|d| d.bit(i))
            .filter(|b| *b != VZ)
            .collect();
        *bit = resolve_bit(name, &ds, idle.bit(i));
    }
    Value::from_bits(bits)
}

/// Resolve one net bit from the participating (non-z) driver bits and the
/// pull/idle bit: wand lets 0 dominate, wor lets 1, tri yields x on conflict.
fn resolve_bit(name: &str, ds: &[u8], idle_bit: u8) -> u8 {
    let xish = ds.iter().any(|b| is_xz(*b));
    use hdl_ir::internal_names::*;
    match name {
        _ if name == FUNC_RESOLVE_WAND => {
            if ds.contains(&V0) {
                V0
            } else if xish {
                VX
            } else if ds.contains(&V1) {
                V1
            } else {
                idle_bit
            }
        }
        _ if name == FUNC_RESOLVE_WOR => {
            if ds.contains(&V1) {
                V1
            } else if xish {
                VX
            } else if ds.contains(&V0) {
                V0
            } else {
                idle_bit
            }
        }
        _ => {
            if ds.is_empty() {
                idle_bit
            } else if ds.iter().all(|b| *b == ds[0]) {
                ds[0]
            } else {
                VX
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_net;
    use hdl_ir::value::{Value, V0, V1, VX, VZ};

    /// resolve_net with driver bit-vectors plus the idle bit-vector (last arg).
    fn rn(name: &str, drivers: &[&[u8]], idle: &[u8]) -> Vec<u8> {
        let mut vals: Vec<Value> = drivers
            .iter()
            .map(|d| Value::from_bits(d.to_vec()))
            .collect();
        vals.push(Value::from_bits(idle.to_vec()));
        resolve_net(name, &vals).bits()
    }

    #[test]
    fn resolve_wand_table() {
        // wand: 0 dominates, then x, then 1, else the idle bit.
        assert_eq!(rn("$resolve_wand", &[&[V1], &[V0], &[VZ]], &[VZ]), vec![V0]);
        assert_eq!(rn("$resolve_wand", &[&[V1], &[VX], &[VZ]], &[VZ]), vec![VX]);
        assert_eq!(rn("$resolve_wand", &[&[V1], &[VZ]], &[VZ]), vec![V1]);
        assert_eq!(rn("$resolve_wand", &[&[VZ], &[VZ]], &[VZ]), vec![VZ]);
        // Pull/idle value applies only when no driver participates.
        assert_eq!(rn("$resolve_wand", &[&[VZ]], &[V1]), vec![V1]);
    }

    #[test]
    fn resolve_wor_table() {
        // wor: 1 dominates, then x, then 0, else the idle bit.
        assert_eq!(rn("$resolve_wor", &[&[V1], &[V0], &[VZ]], &[VZ]), vec![V1]);
        assert_eq!(rn("$resolve_wor", &[&[V0], &[VX], &[VZ]], &[VZ]), vec![VX]);
        assert_eq!(rn("$resolve_wor", &[&[V0], &[VZ]], &[VZ]), vec![V0]);
        assert_eq!(rn("$resolve_wor", &[&[VZ]], &[V0]), vec![V0]);
    }

    #[test]
    fn resolve_tri_conflict_and_idle() {
        // Conflict between two drivers -> x; agreement -> the value.
        assert_eq!(
            rn("$resolve_tri", &[&[V1, V0], &[V0, V1]], &[VZ, VZ]),
            vec![VX, VX]
        );
        assert_eq!(
            rn("$resolve_tri", &[&[V1, V0], &[V1, V0]], &[VZ, VZ]),
            vec![V1, V0]
        );
        // No participating driver -> idle (last arg), here pulled to 1.
        assert_eq!(rn("$resolve_tri", &[&[VZ, VZ]], &[V1, V1]), vec![V1, V1]);
        // Drivers resize to the idle (target) width: low bits are kept.
        assert_eq!(rn("$resolve_tri", &[&[V1, V0, V0, V0]], &[VZ]), vec![V1]);
    }
}
