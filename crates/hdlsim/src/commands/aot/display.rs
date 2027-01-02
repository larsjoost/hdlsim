//! Checked display-format emission and runtime rendering helpers.

use super::codegen::Codegen;
use super::fmt::{format_parts, FormatArg, FormatPart};
use hdl_ir::Expr;
use std::fmt::Write as _;

impl Codegen<'_> {
    pub(super) fn emit_display(&mut self, args: &[Expr], is_error: bool, newline: bool, pad: &str) {
        let scope = self.current_scope.clone();
        self.emit_display_at(args, is_error, newline, pad, &scope);
    }

    pub(super) fn emit_display_at(
        &mut self,
        args: &[Expr],
        is_error: bool,
        newline: bool,
        pad: &str,
        scope: &str,
    ) {
        let macro_name = match (is_error, newline) {
            (true, true) => "eprintln",
            (true, false) => "eprint",
            (false, true) => "println",
            (false, false) => "print",
        };
        let (parts, offset) = match format_parts(args) {
            Ok(parts) => parts,
            Err(reason) => unreachable!("display format rejected by check_caps: {reason}"),
        };
        let (rust_fmt, values) = self.display_format(parts, args, offset, scope);
        let values = if values.is_empty() {
            String::new()
        } else {
            format!(", {}", values.join(", "))
        };
        writeln!(self.out, "{pad}{macro_name}!({rust_fmt:?}{values});")
            .expect("write to String is infallible");
    }

    fn display_format(
        &self,
        parts: Vec<FormatPart>,
        args: &[Expr],
        offset: usize,
        scope: &str,
    ) -> (String, Vec<String>) {
        let mut rust_fmt = String::new();
        let mut values = Vec::new();
        let mut argi = offset;
        for part in parts {
            match part {
                FormatPart::Literal(text) => rust_fmt.push_str(&escape_braces(&text)),
                FormatPart::Scope => {
                    let name = super::fmt::hierarchy_name(self.flat, scope);
                    rust_fmt.push_str(&escape_braces(&name));
                }
                FormatPart::Arg(kind) => {
                    let index = argi;
                    argi += 1;
                    let Some(e) = args.get(index) else {
                        continue;
                    };
                    rust_fmt.push_str("{}");
                    values.push(self.display_arg(kind, e));
                }
            }
        }
        while argi < args.len() {
            rust_fmt.push_str("{}");
            values.push(self.display_grouped(&args[argi], 4, 16));
            argi += 1;
        }
        (rust_fmt, values)
    }

    fn display_arg(&self, kind: FormatArg, e: &Expr) -> String {
        match kind {
            FormatArg::Hex => self.display_grouped(e, 4, 16),
            FormatArg::Decimal => format!("(({}) as u64).to_string()", self.display_value(e)),
            FormatArg::Float(spec) => self.display_float(e, spec),
            FormatArg::Strength => self.display_strength(e),
            FormatArg::Binary => {
                self.uses_display_helpers.set(true);
                let value = self.display_value(e);
                let width = self.expr_width(e);
                if self.aot_4state() {
                    let x_mask = self.display_x_mask(e);
                    format!("self.hdl_binary_x({value}, {x_mask}, {width})")
                } else {
                    format!("self.hdl_binary({value}, {width})")
                }
            }
            FormatArg::Octal => self.display_grouped(e, 3, 8),
            FormatArg::Char => {
                self.uses_display_helpers.set(true);
                format!("self.hdl_char({})", self.display_value(e))
            }
            FormatArg::String => {
                self.uses_string.set(true);
                let value = self.display_value(e);
                let value = if self.aot_4state() {
                    let x_mask = self.display_x_mask(e);
                    format!("({value}) & !({x_mask})")
                } else {
                    value
                };
                format!("Self::hdl_string({}, {})", value, self.expr_width(e))
            }
            FormatArg::Time => format!(
                "((({}) as u64) / {}).to_string()",
                self.display_value(e),
                self.flat.time_precision_fs
            ),
        }
    }

    fn display_float(&self, e: &Expr, spec: char) -> String {
        let value = self.display_value(e);
        let float = if self.expr_is_real(e) && !matches!(e, Expr::Call { .. }) {
            format!("f64::from_bits(({value}) as u64)")
        } else {
            format!("(({value}) as u64) as f64")
        };
        let formatted = match spec {
            'f' => format!("format!(\"{{:.6}}\", {float})"),
            'e' => format!("format!(\"{{:e}}\", {float})"),
            'g' => format!("format!(\"{{}}\", {float})"),
            _ => unreachable!("float format rejected by check_caps"),
        };
        if self.aot_4state() {
            let x_mask = self.display_x_mask(e);
            format!("if ({x_mask}) != 0 {{ \"x\".to_string() }} else {{ {formatted} }}")
        } else {
            formatted
        }
    }

    fn display_strength(&self, e: &Expr) -> String {
        if self.expr_width(e) == 1 {
            let value = self.display_value(e);
            let known = format!(
                "if ({value}) as u64 & 1 != 0 {{ \"St1\".to_string() }} else {{ \"St0\".to_string() }}"
            );
            if self.aot_4state() {
                let x_mask = self.display_x_mask(e);
                return format!(
                    "if ({x_mask}) & 1 != 0 {{ \"StX\".to_string() }} else {{ {known} }}"
                );
            }
            return known;
        }
        format!("format!(\"St{{}}\", {})", self.display_grouped(e, 4, 16))
    }

    fn display_grouped(&self, e: &Expr, bits: usize, base: u32) -> String {
        self.uses_display_helpers.set(true);
        let value = self.display_value(e);
        let width = self.expr_width(e);
        if self.aot_4state() {
            let x_mask = self.display_x_mask(e);
            format!("self.hdl_grouped_x({value}, {x_mask}, {width}, {bits}, {base})")
        } else {
            format!("self.hdl_grouped({value}, {width}, {bits}, {base})")
        }
    }

    /// X-mask expression for a display argument in 4-state mode. Bare
    /// signal reads use the stored `sig_x` sidecar; compound expressions
    /// use `gen_expr_x` (the bitwise fragment); everything else is known.
    fn display_x_mask(&self, e: &Expr) -> String {
        match e {
            Expr::Sig(sid) => format!("(self.sig_x[{sid}] as u128)"),
            Expr::Call { name, args, .. } => {
                if let Some(code) = super::sv_call::call_fragment_x(self, name, args) {
                    return format!("(({code}) as u128)");
                }
                let masks: Vec<String> = args.iter().map(|a| self.display_x_mask(a)).collect();
                if masks.is_empty() {
                    format!("0{}", self.ty)
                } else {
                    format!("({})", masks.join(" | "))
                }
            }
            _ => {
                let x = self.gen_expr_x(e);
                format!("(({x}) as u128)")
            }
        }
    }

    fn display_value(&self, e: &Expr) -> String {
        if let Expr::Lit(v) = e {
            return format!("{}u128", super::codegen::value_to_u128(v));
        }
        format!("(({}) as u128)", self.gen_expr(e))
    }

    pub(super) fn emit_display_helpers(&mut self) {
        if !self.uses_display_helpers.get() {
            return;
        }
        self.out.push_str("impl Sim {\n");
        if self.aot_4state() {
            self.emit_grouped_x_helper();
            self.emit_binary_x_helper();
        } else {
            self.emit_grouped_helper();
            self.emit_binary_helper();
        }
        self.emit_char_helper();
        self.out.push_str("}\n\n");
    }

    fn emit_grouped_helper(&mut self) {
        self.out.push_str(
            r#"    fn hdl_grouped(&self, value: u128, width: usize, bits: usize, base: u32) -> String {
        let mut out = String::new();
        let groups = width.div_ceil(bits);
        for group in (0..groups).rev() {
            let mut digit = 0u8;
            let mut unknown = false;
            for offset in 0..bits {
                let index = group * bits + offset;
                if index >= width {
                    unknown = true;
                } else if index < 128 && (value >> index) & 1 != 0 {
                    digit |= 1 << offset;
                }
            }
            if unknown {
                out.push('x');
            } else {
                out.push(char::from_digit(digit as u32, base).unwrap_or('?'));
            }
        }
        out
    }
"#,
        );
    }

    fn emit_binary_helper(&mut self) {
        self.out.push_str(
            r#"    fn hdl_binary(&self, value: u128, width: usize) -> String {
        (0..width)
            .rev()
            .map(|index| if index < 128 && (value >> index) & 1 != 0 { '1' } else { '0' })
            .collect()
    }
"#,
        );
    }

    fn emit_grouped_x_helper(&mut self) {
        self.out.push_str(
            r#"    fn hdl_grouped_x(&self, value: u128, x_mask: u128, width: usize, bits: usize, base: u32) -> String {
        let mut out = String::new();
        let groups = width.div_ceil(bits);
        for group in (0..groups).rev() {
            let mut digit = 0u8;
            let mut unknown = false;
            for offset in 0..bits {
                let index = group * bits + offset;
                if index >= width {
                    unknown = true;
                } else if index < 128 && (x_mask >> index) & 1 != 0 {
                    unknown = true;
                } else if index < 128 && (value >> index) & 1 != 0 {
                    digit |= 1 << offset;
                }
            }
            if unknown {
                out.push('x');
            } else {
                out.push(char::from_digit(digit as u32, base).unwrap_or('?'));
            }
        }
        out
    }
"#,
        );
    }

    fn emit_binary_x_helper(&mut self) {
        self.out.push_str(
            r#"    fn hdl_binary_x(&self, value: u128, x_mask: u128, width: usize) -> String {
        (0..width)
            .rev()
            .map(|index| {
                if index < 128 && (x_mask >> index) & 1 != 0 {
                    'x'
                } else if index < 128 && (value >> index) & 1 != 0 {
                    '1'
                } else {
                    '0'
                }
            })
            .collect()
    }
"#,
        );
    }

    fn emit_char_helper(&mut self) {
        self.out.push_str(
            r#"    fn hdl_char(&self, value: u128) -> String {
        let byte = value as u8;
        if byte.is_ascii() {
            (byte as char).to_string()
        } else {
            "?".to_string()
        }
    }
"#,
        );
    }
}

fn escape_braces(s: &str) -> String {
    s.replace('{', "{{").replace('}', "}}")
}
