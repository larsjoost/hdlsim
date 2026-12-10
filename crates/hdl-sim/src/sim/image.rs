//! Rendering `t'image(x)` values as strings.
//!
//! Extracted from the `Expr::ToString` evaluation arm in `sim.rs` so the
//! spelling rules live in one testable place: real values print decimal,
//! booleans spell `true`/`false` (never the `-1`/`1`/`0` of the underlying
//! bit encoding), signed integers sign-extend from their own width, and
//! unknown stays visible as `x`.

use hdl_ir::value::{Value, V0, V1, VDASH, VH, VL, VU, VW, VZ};

/// LRM 14.1 real image format: one digit before the decimal point, six
/// after, and an explicit two-digit signed exponent (`real'image(2.5)` is
/// "2.500000e+00", `real'image(0.5)` is "5.000000e-01").
pub(super) fn format_real_image(f: f64) -> String {
    if f == 0.0 {
        return "0.000000e+00".to_string();
    }
    // Rust's `{:.6e}` spells "2.500000e0" / "5.000000e-1"; normalize the
    // exponent to a signed two-digit field.
    let s = format!("{f:.6e}");
    match s.split_once('e') {
        Some((mant, exp)) => {
            let e: i32 = exp.parse().unwrap_or(0);
            let sign = if e < 0 { "-" } else { "+" };
            format!("{mant}e{sign}{:02}", e.unsigned_abs())
        }
        None => s,
    }
}

/// Render a value the way `t'image` spells it. `real` selects the float
/// rendering; `boolean` marks a `boolean'image` operand (1-bit values spell
/// `true`/`false`, wider operands keep the decimal rendering — loose typing
/// can put a natural under a boolean prefix); `signed` sign-extends;
/// `enum_lits` (non-empty) indexes the prefix enum's literal list — the
/// image of an enumeration value names its literal, never prints position.
pub(super) fn format_image(
    v: &Value,
    real: bool,
    signed: bool,
    boolean: bool,
    enum_lits: &[String],
) -> String {
    if real {
        match v.to_f64() {
            Some(f) => format!("{}", f),
            None => "x".to_string(),
        }
    } else if !enum_lits.is_empty() {
        match v.to_u64() {
            Some(p) if (p as usize) < enum_lits.len() => enum_lits[p as usize].clone(),
            _ => "x".to_string(),
        }
    } else if boolean && v.width() == 1 {
        match v.to_u64() {
            Some(b) if b & 1 == 1 => "true".to_string(),
            Some(_) => "false".to_string(),
            None => "x".to_string(),
        }
    } else if v.width() == 1 {
        // A 1-bit image spells the std_logic character (`std_ulogic'image('Z')`
        // is "'Z'"); numeric 1-bit values render identically (0/1).
        match v.bit(0) {
            V0 => "0".to_string(),
            V1 => "1".to_string(),
            VZ => "Z".to_string(),
            VDASH => "-".to_string(),
            VU => "U".to_string(),
            VW => "W".to_string(),
            VL => "L".to_string(),
            VH => "H".to_string(),
            _ => "X".to_string(),
        }
    } else if signed {
        // Signed integer image: sign-extend from the value's own
        // width (`integer'image(-1)` is "-1", not 4294967295).
        match v.to_i64() {
            Some(n) => n.to_string(),
            None => "x".to_string(),
        }
    } else {
        match v.to_u64() {
            Some(n) => n.to_string(),
            None => "x".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boolean_spelling_only_for_one_bit_values() {
        let t = Value::from_u64(1, 1);
        let f = Value::from_u64(1, 0);
        assert_eq!(format_image(&t, false, false, true, &[]), "true");
        assert_eq!(format_image(&f, false, false, true, &[]), "false");
        // Wider operand under a boolean prefix: decimal fallback.
        let wide = Value::from_u64(32, 0xFFFF_FFFF);
        assert_eq!(format_image(&wide, false, false, true, &[]), "4294967295");
    }

    #[test]
    fn signed_and_unknown_renderings() {
        let minus1 = Value::from_u64(4, 0xF);
        assert_eq!(format_image(&minus1, false, true, false, &[]), "-1");
        assert_eq!(format_image(&minus1, false, false, false, &[]), "15");
        assert_eq!(format_image(&Value::x(1), false, false, true, &[]), "x");
        let f = Value::from_f64(1.5);
        assert_eq!(format_image(&f, true, false, false, &[]), "1.5");
    }

    #[test]
    fn real_image_uses_lrm_exponent_format() {
        assert_eq!(format_real_image(2.5), "2.500000e+00");
        assert_eq!(format_real_image(0.5), "5.000000e-01");
        assert_eq!(format_real_image(-1.5), "-1.500000e+00");
        assert_eq!(format_real_image(0.0), "0.000000e+00");
        assert_eq!(format_real_image(150.0), "1.500000e+02");
    }

    #[test]
    fn enum_image_names_the_literal() {
        let lits = [
            "unknown".to_string(),
            "radians".to_string(),
            "degrees".to_string(),
        ];
        // Position 1 spells "radians", never "1" — even at 1 bit wide.
        let one = Value::from_u64(1, 1);
        assert_eq!(format_image(&one, false, false, false, &lits), "radians");
        let two = Value::from_u64(3, 2);
        assert_eq!(format_image(&two, false, false, false, &lits), "degrees");
        // Out-of-range and X positions render as x.
        let nine = Value::from_u64(4, 9);
        assert_eq!(format_image(&nine, false, false, false, &lits), "x");
        assert_eq!(format_image(&Value::x(3), false, false, false, &lits), "x");
        // A 1-bit value with no enum table keeps the std_logic spelling.
        assert_eq!(format_image(&one, false, false, false, &[]), "1");
    }
}
