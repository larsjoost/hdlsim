//! Format string decoding for $display/$error at codegen time.
//!
//! The format string is a literal known at codegen time. We extract it
//! from the Value (bits → bytes, MSB first), parse Verilog format
//! specifiers (%h, %d, %s, …), and emit a Rust println!/eprintln! with
//! the converted format string and runtime expression arguments.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::value::V1;
use hdl_ir::{Expr, Value};
use std::fmt::Write as _;

/// Extract a string from a Value: bits → bytes, MSB chunk first,
/// skipping null bytes. Matches the interpreter's `string_of`.
pub fn string_of(v: &Value) -> String {
    let bits = v.bits();
    let mut bytes = Vec::new();
    for chunk in bits.chunks(8).rev() {
        let mut byte = 0u8;
        for (j, &b) in chunk.iter().enumerate() {
            if b == V1 {
                byte |= 1 << j;
            }
        }
        if byte != 0 {
            bytes.push(byte);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Parse a Verilog format string into Rust format string + arg count.
/// Returns the Rust format string and the number of args consumed.
pub fn parse_format(fmt: &str) -> (String, usize) {
    let mut rust = String::new();
    let mut arg_count = 0;
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            skip_modifiers(&mut chars);
            let spec = chars.next().unwrap_or('%');
            emit_spec(spec, &mut rust, &mut arg_count);
        } else if c == '{' || c == '}' {
            rust.push(c);
            rust.push(c);
        } else {
            rust.push(c);
        }
    }
    (rust, arg_count)
}

/// Skip flags/width modifiers after '%': %0d, %5h, %-10s …
fn skip_modifiers(chars: &mut std::iter::Peekable<std::str::Chars>) {
    while matches!(chars.peek(), Some(d) if d.is_ascii_digit() || *d == '.' || *d == '-') {
        chars.next();
    }
}

/// Emit the Rust format fragment for one Verilog format specifier.
fn emit_spec(spec: char, rust: &mut String, arg_count: &mut usize) {
    match spec {
        '%' => rust.push('%'),
        'h' | 'x' => {
            rust.push_str("{:x}");
            *arg_count += 1;
        }
        'd' | 'c' | 's' | 't' => {
            rust.push_str("{}");
            *arg_count += 1;
        }
        'b' => {
            rust.push_str("{:b}");
            *arg_count += 1;
        }
        'o' => {
            rust.push_str("{:o}");
            *arg_count += 1;
        }
        other => {
            rust.push('%');
            rust.push(other);
        }
    }
}

/// Check if the first arg is a format string literal and return the
/// parsed (rust_format, arg_offset) if so.
pub fn detect_format(args: &[Expr]) -> Option<(String, usize)> {
    let Some(Expr::Lit(v)) = args.first() else {
        return None;
    };
    let text = string_of(v);
    // Heuristic: it's a format string if it contains '%' or there are
    // more args beyond the first.
    if text.contains('%') || args.len() > 1 {
        let (rust_fmt, _count) = parse_format(&text);
        Some((rust_fmt, 1))
    } else {
        // Single string literal with no % — print it directly.
        Some((escape_braces(&text), 1))
    }
}

fn escape_braces(s: &str) -> String {
    s.replace('{', "{{").replace('}', "}}")
}

pub(super) fn dynamic_string_width(flat: &Flat, e: &Expr) -> Option<usize> {
    let width = match e {
        Expr::Lit(v) if v.is_known() && !v.real => v.width(),
        Expr::Lit(_) => return None,
        Expr::Sig(sid) => flat.signals[*sid as usize].width,
        Expr::Signed(e) => dynamic_string_width(flat, e)?,
        Expr::Resize { e, width, .. } => {
            dynamic_string_width(flat, e)?;
            *width
        }
        Expr::Sel { e, msb, lsb } => {
            dynamic_string_width(flat, e)?;
            super::select::select_width(flat, e, msb, lsb)?
        }
        Expr::Concat(parts) => parts.iter().try_fold(0usize, |total, part| {
            total.checked_add(dynamic_string_width(flat, part)?)
        })?,
        _ => return None,
    };
    (width > 0 && width % 8 == 0 && width <= 128).then_some(width)
}

impl Codegen<'_> {
    pub(super) fn emit_string_helper(&mut self) {
        if !self.uses_string.get() {
            return;
        }
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "    fn hdl_string(&self, value: u128, width: usize) -> String {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let mut bytes = Vec::new();")
            .expect("write to String is infallible");
        writeln!(self.out, "        for index in (0..width / 8).rev() {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let byte = (value >> (index * 8)) as u8;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            if byte != 0 {{ bytes.push(byte); }}")
            .expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(
            self.out,
            "        String::from_utf8_lossy(&bytes).into_owned()"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
    }
}
