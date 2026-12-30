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

#[derive(Clone, Copy)]
pub(super) enum FormatArg {
    Hex,
    Decimal,
    Binary,
    Octal,
    Char,
    String,
    Time,
    Float(char),
    Strength,
}

pub(super) enum FormatPart {
    Literal(String),
    Arg(FormatArg),
    Scope,
}

pub(super) fn format_parts(args: &[Expr]) -> Result<(Vec<FormatPart>, usize), String> {
    let Some(Expr::Lit(v)) = args.first() else {
        return Ok((Vec::new(), 0));
    };
    parse_format(&string_of(v)).map(|parts| (parts, 1))
}

fn parse_format(fmt: &str) -> Result<Vec<FormatPart>, String> {
    let mut parts = Vec::new();
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            parts.push(FormatPart::Literal(c.to_string()));
            continue;
        }
        skip_modifiers(&mut chars);
        let spec = chars.next().unwrap_or('\n');
        parts.push(format_spec(spec)?);
    }
    Ok(parts)
}

/// Skip flags/width modifiers after '%': %0d, %5h, %-10s …
fn skip_modifiers(chars: &mut std::iter::Peekable<std::str::Chars>) {
    while matches!(chars.peek(), Some(d) if d.is_ascii_digit() || *d == '.' || *d == '-') {
        chars.next();
    }
}

fn format_spec(spec: char) -> Result<FormatPart, String> {
    let arg = match spec {
        '%' => return Ok(FormatPart::Literal("%".into())),
        'h' | 'x' => FormatArg::Hex,
        'd' => FormatArg::Decimal,
        'b' => FormatArg::Binary,
        'o' => FormatArg::Octal,
        'c' => FormatArg::Char,
        's' => FormatArg::String,
        't' => FormatArg::Time,
        'e'..='g' => FormatArg::Float(spec),
        'v' => FormatArg::Strength,
        'm' => return Ok(FormatPart::Scope),
        other => return Ok(FormatPart::Literal(format!("%{other}"))),
    };
    Ok(FormatPart::Arg(arg))
}

pub(super) fn hierarchy_name(flat: &Flat, scope: &str) -> String {
    let top = flat
        .scopes
        .get(flat.top_scope as usize)
        .filter(|scope| !scope.name.is_empty())
        .or_else(|| {
            flat.scopes
                .iter()
                .find(|scope| scope.parent == Some(flat.top_scope))
        })
        .map(|scope| scope.name.as_str());
    match (top, scope.is_empty()) {
        (Some(top), true) => top.to_string(),
        (Some(top), false) => format!("{top}.{scope}"),
        (None, false) => scope.to_string(),
        (None, true) => String::new(),
    }
}

pub(super) fn string_width(flat: &Flat, e: &Expr) -> Option<usize> {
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
        _ => super::tostring::expr_width(flat, e)?,
    };
    (width > 0 && width <= 128).then_some(width)
}

pub(super) fn dynamic_string_width(flat: &Flat, e: &Expr) -> Option<usize> {
    let width = string_width(flat, e)?;
    (width % 8 == 0).then_some(width)
}

fn display_string_width(flat: &Flat, e: &Expr) -> Option<usize> {
    let width = string_width(flat, e)?;
    (width % 8 == 0 || known_call_free_arg(flat, e)).then_some(width)
}

pub(super) fn known_call_free_arg(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Real(_) => true,
        Expr::Lit(v) => v.is_known(),
        Expr::Sig(sid) => flat
            .signals
            .get(*sid as usize)
            .and_then(|sig| sig.init.as_ref())
            .is_some_and(Value::is_known),
        Expr::Call { name, args, shapes } => {
            let arg_real = |arg: &Expr| super::real::expr_is_real(flat, arg);
            shapes.is_empty()
                && super::funcall::find_function(flat, name, args, &arg_real).is_some()
                && args.iter().all(|arg| known_call_free_arg(flat, arg))
        }
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. } => known_call_free_arg(flat, e),
        Expr::Bin { l, r, .. } => known_call_free_arg(flat, l) && known_call_free_arg(flat, r),
        Expr::Cond { c, t, e } => {
            known_call_free_arg(flat, c)
                && known_call_free_arg(flat, t)
                && known_call_free_arg(flat, e)
        }
        Expr::Concat(parts) => parts.iter().all(|part| known_call_free_arg(flat, part)),
        Expr::Sel { e, msb, lsb } => {
            known_call_free_arg(flat, e)
                && known_call_free_arg(flat, msb)
                && known_call_free_arg(flat, lsb)
        }
        Expr::Idx { e, i } => known_call_free_arg(flat, e) && known_call_free_arg(flat, i),
        Expr::Replicate { count, e } => {
            known_call_free_arg(flat, count) && known_call_free_arg(flat, e)
        }
        _ => false,
    }
}

fn literal_fits_u128(e: &Expr) -> bool {
    let Expr::Lit(v) = e else {
        return false;
    };
    if !v.is_known() {
        return false;
    }
    (128..v.width()).all(|i| v.bit(i) == hdl_ir::value::V0)
}

pub(super) fn check_display(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    let (parts, offset) = format_parts(args)?;
    for e in &args[offset..] {
        if super::expr::expr_width(flat, e) > 128 && !literal_fits_u128(e) {
            return Err("display argument width".into());
        }
    }
    let mut argi = offset;
    for part in parts {
        let FormatPart::Arg(kind) = part else {
            continue;
        };
        let index = argi;
        argi += 1;
        let Some(e) = args.get(index) else {
            continue;
        };
        match kind {
            FormatArg::Float(_)
                if !known_call_free_arg(flat, e)
                    && !(crate::commands::run_options().aot_4state
                        && matches!(e, Expr::Sig(_) | Expr::Call { .. })) =>
            {
                return Err("display float argument".into());
            }
            FormatArg::Strength
                if !known_call_free_arg(flat, e)
                    && !(crate::commands::run_options().aot_4state
                        && matches!(e, Expr::Sig(_) | Expr::Call { .. })) =>
            {
                return Err("display strength argument".into());
            }
            FormatArg::String
                if display_string_width(flat, e).is_none()
                    && !(crate::commands::run_options().aot_4state
                        && string_width(flat, e).is_some()
                        && matches!(e, Expr::Sig(_) | Expr::Call { .. })) =>
            {
                return Err("display string argument".into());
            }
            FormatArg::Time if flat.time_precision_fs == 0 => {
                return Err("display time precision".into());
            }
            _ => {}
        }
    }
    Ok(())
}

impl Codegen<'_> {
    pub(super) fn emit_string_helper(&mut self) {
        if !self.uses_string.get() && !self.uses_sel_string.get() {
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
        writeln!(
            self.out,
            "        for index in (0..width.div_ceil(8)).rev() {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            let shift = index * 8;")
            .expect("write to String is infallible");
        writeln!(self.out, "            let bits = (width - shift).min(8);")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let byte = ((value >> shift) & ((1u128 << bits) - 1)) as u8;"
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
        if self.uses_sel_string.get() {
            self.emit_sel_string_helper();
        }
        writeln!(self.out, "}}").expect("write to String is infallible");
    }

    /// Emit the hdl_sel_string helper (dynamic string slice for report
    /// messages). Called from emit_string_helper inside the impl block.
    fn emit_sel_string_helper(&mut self) {
        writeln!(self.out).expect("write to String is infallible");
        writeln!(
            self.out,
            "    /// Dynamic string slice: extract bits [lsb..=msb] from"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "    /// `inner` (clamped to `inner_width`) and render as a String."
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "    fn hdl_sel_string(&self, inner: u128, msb: u128, lsb: u128, inner_width: usize) -> String {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let max_idx = inner_width.saturating_sub(1);"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let m = (msb.min(max_idx as u128)) as u32;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let l = (lsb.min(m as u128)) as u32;")
            .expect("write to String is infallible");
        writeln!(self.out, "        let len = (m - l + 1) as usize;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let shifted = inner.checked_shr(l).unwrap_or(0);"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let mask = if len >= 128 {{ u128::MAX }} else {{ (1u128 << len) - 1 }};"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let value = shifted & mask;")
            .expect("write to String is infallible");
        writeln!(self.out, "        self.hdl_string(value, len)")
            .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }
}
