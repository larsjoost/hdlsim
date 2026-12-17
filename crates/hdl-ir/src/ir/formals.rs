//! Formal-class and runtime dim-shape attribute machinery: the object
//! class of a subprogram formal (LRM 1076 §4.3) and the `SigAttr`
//! attribute names the call-side shape binds emit for a multi-dim formal
//! whose actual's shape is not statically known.

use super::*;

/// Formal argument object class (LRM 1076 §4.3): the keyword before the
/// colon of an interface declaration. Defaults when unmarked: `constant`
/// for `in` mode, `variable` for `out`/`inout`. A `signal`-class formal's
/// assignments are signal assignments on the actual — delta-delayed driver
/// updates, which the kernel forwards — so on return the frame image must
/// not also be written back inline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FormalClass {
    Constant,
    Variable,
    Signal,
}

/// The `SigAttr` attribute names of the runtime per-dimension shape reads:
/// `dim{K}_lo` / `dim{K}_count` for dimension `K` (0-based, capped at 4
/// dimensions). The call-side shape binds emit them for a multi-dim formal
/// whose actual's shape is not statically known (unconstrained or
/// generic-constrained port actuals); the simulator answers from the
/// actual's flat dim table (see `FlatSig::dims`).
pub fn dim_attr(k: usize, lo: bool) -> &'static str {
    match (k, lo) {
        (0, true) => "dim0_lo",
        (0, false) => "dim0_count",
        (1, true) => "dim1_lo",
        (1, false) => "dim1_count",
        (2, true) => "dim2_lo",
        (2, false) => "dim2_count",
        (_, true) => "dim3_lo",
        (_, false) => "dim3_count",
    }
}

/// Inverse of [`dim_attr`]: parse a `dim{K}_{lo,count}` attribute name into
/// its (dimension, is-low-index) pair. `None` for the scalar-shape attrs
/// (`length`, `high`, …).
pub fn parse_dim_attr(attr: &str) -> Option<(usize, bool)> {
    let rest = attr.strip_prefix("dim")?;
    let (k, kind) = rest.split_once('_')?;
    let k = k.parse::<usize>().ok()?;
    let lo = match kind {
        "lo" => true,
        "count" => false,
        _ => return None,
    };
    (k <= 3).then_some((k, lo))
}
