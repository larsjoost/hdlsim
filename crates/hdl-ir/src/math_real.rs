//! ieee.math_real transcendental evaluation. The embedded spec
//! (`crates/hdl-lib/stdlib/ieee/math_real.vhd`) declares the functions
//! bodiless; the lowerer routes their calls to `$mathreal::<op>` and this
//! module is the single implementation, shared by the const-eval engine
//! (`verilog_lower/ce_call.rs`) and the simulation kernel
//! (`hdl-sim/sim/eval_call.rs`).

/// IEEE 1800-2017 20.8.1: `$clog2(N) = ceil(log2(N))` — 0 for N ≤ 1,
/// 9 for 512 (not the bits-needed-to-represent count, which is 10).
/// Shared by the const-eval engine and the simulation kernel.
pub fn clog2_ceil(n: u64) -> u64 {
    if n <= 1 {
        0
    } else {
        (64 - (n - 1).leading_zeros()) as u64
    }
}

/// Apply one math_real builtin to already-evaluated operands. `None`
/// where an operand is unknown (X), the op/arity does not match, or the
/// result leaves the real domain (log of a negative, NaN) — the caller
/// falls back to X, matching a simulator's out-of-domain behavior.
pub fn math_real_call(op: &str, xs: &[Option<f64>]) -> Option<f64> {
    let r = match (op, xs) {
        ("sqrt", [Some(x)]) => x.sqrt(),
        ("log", [Some(x)]) => x.ln(),
        ("log2", [Some(x)]) => x.log2(),
        ("log10", [Some(x)]) => x.log10(),
        ("exp", [Some(x)]) => x.exp(),
        ("sin", [Some(x)]) => x.sin(),
        ("cos", [Some(x)]) => x.cos(),
        ("tan", [Some(x)]) => x.tan(),
        ("arcsin", [Some(x)]) => x.asin(),
        ("arccos", [Some(x)]) => x.acos(),
        // `arctan(y[, x])`: the two-arg form is the quadrant-correct
        // arctan(y/x) — atan2. The one-arg form defaults x to 1.0
        // (the spec's recorded default).
        ("arctan", [Some(y)]) => y.atan2(1.0),
        ("arctan", [Some(y), Some(x)]) => y.atan2(*x),
        // `arctanh(x)` = 0.5*ln((1+x)/(1-x)) for |x| < 1; f64::atanh
        // returns NaN outside that domain, folded to None below.
        ("arctanh", [Some(x)]) => x.atanh(),
        ("floor", [Some(x)]) => x.floor(),
        ("ceil", [Some(x)]) => x.ceil(),
        // `round` is half away from zero; `trunc` is toward zero.
        ("round", [Some(x)]) => x.round(),
        ("trunc", [Some(x)]) => x.trunc(),
        _ => return None,
    };
    r.is_finite().then_some(r)
}

#[cfg(test)]
mod tests {
    use super::math_real_call;

    fn one(x: f64) -> [Option<f64>; 1] {
        [Some(x)]
    }

    #[test]
    fn evaluates_transcendentals() {
        assert!((math_real_call("sqrt", &one(2.0)).unwrap() - 2f64.sqrt()).abs() < 1e-12);
        assert!((math_real_call("log2", &one(8.0)).unwrap() - 3.0).abs() < 1e-12);
        assert!((math_real_call("arctan", &one(1.0)).unwrap() - (1f64).atan2(1.0)).abs() < 1e-12);
        assert!((math_real_call("arctanh", &one(0.5)).unwrap() - 0.5493061443340548).abs() < 1e-12);
        assert_eq!(math_real_call("round", &one(2.5)), Some(3.0));
        assert_eq!(math_real_call("round", &one(-2.5)), Some(-3.0));
        assert_eq!(math_real_call("trunc", &one(2.9)), Some(2.0));
        assert_eq!(math_real_call("trunc", &one(-2.9)), Some(-2.0));
        assert_eq!(math_real_call("nope", &one(1.0)), None);
        assert_eq!(math_real_call("sqrt", &[None]), None);
    }

    #[test]
    fn out_of_domain_folds_to_none() {
        assert_eq!(math_real_call("sqrt", &one(-1.0)), None);
        assert_eq!(math_real_call("log", &one(0.0)), None);
        assert_eq!(math_real_call("arctanh", &one(1.5)), None);
    }
}
