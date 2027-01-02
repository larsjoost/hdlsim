//! Runtime 'image rendering for report/assert messages.
//!
//! In report context the 'image result is consumed immediately as a
//! string, so the AOT emits runtime formatting code producing a Rust
//! String directly — no fixed-width Value needed. This lifts the
//! "dynamic report message" / "unsupported tostring expr" fallbacks
//! for the ubiquitous `report "count=" & integer'image(n)` pattern.
//! Default mode admits only proven-known operands. The 4-state mode also
//! admits operands whose sidecar X mask is exact.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::Expr;

/// Whether a report message expression is supported: a literal string,
/// a fixed-width value (existing hdl_string path), or a Concat/ToString
/// tree whose leaves are all supported.
pub(super) fn message_supported(flat: &Flat, e: &Expr) -> bool {
    if super::expr::lit_string(e).is_some() {
        return true;
    }
    if super::fmt::string_width(flat, e).is_some() {
        return true;
    }
    match e {
        Expr::ToString { e: inner, .. } => operand_supported(flat, inner),
        Expr::Call { name, args, .. } => {
            super::tostring::check_report_call(flat, name, args).is_ok()
        }
        Expr::Concat(parts) => parts.iter().all(|p| message_supported(flat, p)),
        Expr::Signed(inner) => message_supported(flat, inner),
        Expr::Resize { e: inner, .. } if super::tostring::string_shape(inner) => {
            message_supported(flat, inner)
        }
        // Dynamic string slice: msg(i to j) with runtime bounds. The
        // result width is dynamic, consumed as a runtime String via
        // hdl_sel_string.
        Expr::Sel { e: base, msb, lsb } => {
            let base_width = super::expr::expr_width(flat, base);
            base_width > 0
                && base_width <= 128
                && base_width % 8 == 0
                && super::check::check_expr(flat, base).is_ok()
                && super::check::check_expr(flat, msb).is_ok()
                && super::check::check_expr(flat, lsb).is_ok()
        }
        _ => false,
    }
}

/// The operand of a ToString must itself be a checkable expression.
fn operand_supported(flat: &Flat, e: &Expr) -> bool {
    super::tostring::check_report_operand(flat, e).is_ok()
}

impl Codegen<'_> {
    /// Emit the hdl_image runtime helper into the generated Sim impl.
    /// Mirrors the interpreter's `format_image` for 2-state values:
    /// boolean 1-bit spells true/false, enum indices name the literal,
    /// 1-bit values spell the std_logic char, signed sign-extends,
    /// everything else prints unsigned decimal.
    pub(super) fn emit_image_helper(&mut self) {
        if !self.uses_image.get() {
            return;
        }
        self.out.push_str(
            r#"impl Sim {
    fn hdl_image(value: u128, width: usize, signed: bool, boolean: bool, enum_lits: &[&str], x_mask: u128) -> String {
        if !enum_lits.is_empty() {
            if x_mask != 0 { return "x".to_string(); }
            return enum_lits.get(value as usize).map(|s| s.to_string()).unwrap_or_else(|| "x".to_string());
        }
        if boolean && width == 1 {
            if x_mask & 1 != 0 { return "x".to_string(); }
            return if value & 1 == 1 { "true" } else { "false" }.to_string();
        }
        if width == 1 {
            if x_mask & 1 != 0 { return "X".to_string(); }
            return if value & 1 == 1 { "1" } else { "0" }.to_string();
        }
        if x_mask != 0 { return "x".to_string(); }
        if signed {
            let shift = 128 - width.min(128);
            let extended = ((value << shift) as i128) >> shift;
            return (extended as i64).to_string();
        }
        (value as u64).to_string()
    }
}
"#,
        );
        self.emit_real_image_helper();
    }

    fn emit_real_image_helper(&mut self) {
        self.out.push_str(
            r#"impl Sim {
    fn hdl_real_image(value: u128, x_mask: u128) -> String {
        if x_mask != 0 { return "x".to_string(); }
        let f = f64::from_bits(value as u64);
        if f == 0.0 { return "0.000000e+00".to_string(); }
        let s = format!("{f:.6e}");
        match s.split_once('e') {
            Some((mant, exp)) => {
                let e = exp.parse::<i32>().unwrap_or(0);
                let sign = if e < 0 { "-" } else { "+" };
                format!("{mant}e{sign}{:02}", e.unsigned_abs())
            }
            None => s,
        }
    }
}
"#,
        );
    }

    pub(super) fn emit_radix_helper(&mut self) {
        if !self.uses_radix.get() {
            return;
        }
        self.out.push_str(
            r#"impl Sim {
    fn hdl_radix_string(value: u128, x_mask: u128, width: usize, radix: u32) -> String {
        let bits_per = match radix { 16 => 4, 8 => 3, _ => 1 };
        let pad = (bits_per - (width % bits_per)) % bits_per;
        let mut out = String::new();
        let mut i = width + pad;
        while i > 0 {
            i -= bits_per;
            let mut digit = 0u32;
            let mut known = true;
            for j in 0..bits_per {
                let idx = i + j;
                if idx < width {
                    if (x_mask >> idx) & 1 != 0 { known = false; }
                    else if (value >> idx) & 1 != 0 { digit |= 1 << j; }
                }
            }
            if known {
                out.push(char::from_digit(digit, radix).unwrap_or('X').to_ascii_uppercase());
            } else {
                out.push('X');
            }
        }
        out
    }
}
"#,
        );
    }

    /// Build a Rust expression evaluating to a String for a report
    /// message. Handles literal strings, ToString ('image) nodes, and
    /// Concat trees mixing literals, 'image, and fixed-width values.
    pub(super) fn report_message_code(&self, msg_expr: &Expr) -> String {
        if let Some(msg) = super::expr::lit_string(msg_expr) {
            return format!("{msg:?}");
        }
        match msg_expr {
            Expr::ToString {
                e,
                boolean,
                enum_lits,
            } => self.gen_image_call(e, *boolean, enum_lits),
            Expr::Call { name, args, .. } if super::tostring::is_image_call(name) => {
                self.gen_real_image_call(args)
            }
            Expr::Call { name, args, .. } if super::tostring::is_radix_call(name) => {
                self.gen_radix_call(name, args)
            }
            Expr::Concat(parts) => {
                let codes: Vec<String> =
                    parts.iter().map(|p| self.report_message_code(p)).collect();
                let placeholders = vec!["{}"; codes.len()].join("");
                format!("format!(\"{placeholders}\", {})", codes.join(", "))
            }
            Expr::Signed(inner) => self.report_message_code(inner),
            Expr::Resize { e: inner, .. } if super::tostring::string_shape(inner) => {
                self.report_message_code(inner)
            }
            Expr::Sel { e: base, msb, lsb } => {
                let value = self.gen_expr(base);
                let msb_code = self.gen_expr(msb);
                let lsb_code = self.gen_expr(lsb);
                let width = self.expr_width(base);
                self.uses_string.set(true);
                self.uses_sel_string.set(true);
                format!(
                    "Self::hdl_sel_string(({value}) as u128, ({msb_code}) as u128, ({lsb_code}) as u128, {width})"
                )
            }
            _ => {
                let width = self.expr_width(msg_expr);
                let value = self.gen_expr(msg_expr);
                self.uses_string.set(true);
                format!("Self::hdl_string(({value}) as u128, {width})")
            }
        }
    }

    /// Generate a `Self::hdl_image(...)` call for a ToString operand.
    /// Detects the Signed wrapper (integer'image lowers to
    /// ToString(Signed(n))) and the operand width.
    fn gen_image_call(&self, e: &Expr, boolean: bool, enum_lits: &[String]) -> String {
        let (operand, signed) = match e {
            Expr::Signed(inner) => (inner.as_ref(), true),
            _ => (e, self.expr_signed(e)),
        };
        let value = self.gen_expr(operand);
        let width = self.expr_width(operand);
        let x_mask = if self.aot_4state() {
            self.gen_expr_x(operand)
        } else {
            format!("0{}", self.ty)
        };
        let lits: Vec<String> = enum_lits.iter().map(|l| format!("{l:?}")).collect();
        self.uses_image.set(true);
        format!(
            "Self::hdl_image(({value}) as u128, {width}, {signed}, {boolean}, &[{}], ({x_mask}) as u128)",
            lits.join(", ")
        )
    }
}
