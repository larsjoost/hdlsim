//! Attribute image/value helpers: the shared `'length`/`'high`/`'low`
//! /`'left`/`'right` bound→value mapping and the `t'image(x)` lowering
//! (`'image` of an enum character/boolean, `integer'image`). Split out of
//! `attrs.rs` to keep the module at its standards baseline.

use super::*;

/// Shared bound→value mapping for the `'length`/`'high`/`'low`/`'left`/`'right`
/// family given a dimension's low bound and size: `high`/`left` is the last
/// index, clamped at 0 for empty dimensions. `'left`/`'right` follow the
/// declared range's direction (LRM 1076 §16.2.2: the leftmost/rightmost
/// bound); `asc` defaults to the descending `downto` convention.
pub(super) fn dim_attr_value(attr: &str, lo: i64, sz: usize) -> u64 {
    dim_attr_value_dir(attr, lo, sz, false)
}

pub(super) fn dim_attr_value_dir(attr: &str, lo: i64, sz: usize, asc: bool) -> u64 {
    let hi = (lo + sz as i64 - 1).max(0) as u64;
    match attr {
        "length" => sz as u64,
        "high" => hi,
        "low" => lo.max(0) as u64,
        "left" => {
            if asc {
                lo.max(0) as u64
            } else {
                hi
            }
        }
        _ => {
            if asc {
                hi
            } else {
                lo.max(0) as u64
            } // right
        }
    }
}

impl<'a> Lower<'a> {
    /// Lower `t'image(x)` for the argument node `arg` and the type-mark
    /// `prefix` the attribute is applied to.
    pub(super) fn attr_image_expr(
        &mut self,
        arg: &SyntaxNode,
        env: &HashMap<String, Value>,
        prefix: &str,
    ) -> Expr {
        let e = self.lower_expr(arg, env);
        // `real'image` uses the LRM 14.1 exponent format ("2.500000e+00"),
        // which differs from the plain stdout rendering the shared
        // `ToString` path uses for `to_string(real)` and string `&` — route
        // it to a dedicated builtin so only the attribute changes spelling.
        if prefix.eq_ignore_ascii_case("real") {
            return Expr::Call {
                name: crate::internal_names::FUNC_REAL_IMAGE.into(),
                args: vec![e],
                shapes: Vec::new(),
            };
        }
        // Physical types (`time`, `delay_length`, user `units` declarations)
        // render the base-unit value with a human-readable unit suffix via
        // the shared `fmt_time` formatter — `time'image(now)` is "1.25ns",
        // not the raw femtosecond integer the plain `ToString` path prints.
        // Route by `TypeInfo::Physical` so user-declared physical types take
        // the same path as the built-in `time`.
        if prefix.eq_ignore_ascii_case("time")
            || matches!(
                self.types.get(&prefix.to_ascii_lowercase()),
                Some(TypeInfo::Physical)
            )
        {
            return Expr::Call {
                name: crate::internal_names::FUNC_PHYS_IMAGE.into(),
                args: vec![e],
                shapes: Vec::new(),
            };
        }
        if prefix.eq_ignore_ascii_case("boolean") {
            return self.image_boolean(e);
        }
        // A character-literal enum's image is the literal spelling with
        // its quotes (`std_ulogic'image('1')` is "'1'", LRM 1076 §14.1) —
        // the `ToString` evaluator renders the bare character, so the
        // quotes fold in as static string literals around it.
        let pl = prefix.to_ascii_lowercase();
        if matches!(pl.as_str(), "std_ulogic" | "std_logic" | "bit") {
            return Expr::Concat(vec![
                Expr::Lit(string_value("'")),
                Expr::ToString {
                    e: Box::new(e),
                    boolean: false,
                    enum_lits: Vec::new(),
                },
                Expr::Lit(string_value("'")),
            ]);
        }
        // An enumeration type's image names the literal (LRM 1076 §14.1) —
        // never the decimal position. The literal list rides on the node
        // (identifier spellings, lowercase, declaration order — the form
        // `TypeInfo::Enum` stores) so the evaluator can index it; X folds
        // to `x` in the renderer.
        if let Some(TypeInfo::Enum(lits)) = self.types.get(&pl).cloned() {
            return Expr::ToString {
                e: Box::new(e),
                boolean: false,
                enum_lits: lits,
            };
        }
        // A signed-integer image renders two's complement
        // (`integer'image(-1)` is "-1"): mark the operand so the
        // evaluator sign-extends instead of printing raw bits.
        let e = if matches!(
            self.types.get(&prefix.to_ascii_lowercase()),
            Some(TypeInfo::Integer { signed: true })
        ) {
            Expr::Signed(Box::new(e))
        } else {
            e
        };
        Expr::ToString {
            e: Box::new(e),
            boolean: false,
            enum_lits: Vec::new(),
        }
    }

    /// `boolean'image` spells `true`/`false`, not the decimal bit value
    /// every `ToString` evaluator renders. Fold the constant case here;
    /// non-constant arguments render in the evaluator (`ToString`'s
    /// decimal fallback reads as -1/1/0). Only genuinely 1-bit values
    /// qualify — a wider operand under a `boolean` prefix (loose typing,
    /// e.g. a natural) keeps the decimal rendering.
    fn image_boolean(&self, e: Expr) -> Expr {
        if let Some(v) = self.ce(&e).filter(|v| v.width() == 1) {
            let s = if v.to_u64().unwrap_or(0) & 1 == 1 {
                "true"
            } else {
                "false"
            };
            return Expr::Lit(string_value(s));
        }
        Expr::ToString {
            e: Box::new(e),
            boolean: true,
            enum_lits: Vec::new(),
        }
    }
}
