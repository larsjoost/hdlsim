//! Format-string expansion for `$display`-family tasks: `%h`/`%d`/…/
//! `%m` specifiers, flag/width skipping, and trailing unformatted args.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::value_util::string_of;
use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::Expr;

impl Simulator {
    pub(super) fn fmt_args(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) -> String {
        let mut out = String::new();
        let mut argi = 0;
        let fmt = match args.first() {
            Some(Expr::Lit(v)) if string_of(v).contains('%') || args.len() > 1 => {
                argi = 1;
                string_of(v)
            }
            Some(Expr::Lit(v)) => {
                argi = 1;
                string_of(v)
            }
            _ => String::new(),
        };
        let mut chars = fmt.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%' {
                // Skip flags/width modifiers: %0d, %5h, %-10s …
                while matches!(chars.peek(), Some(d) if d.is_ascii_digit() || *d == '.' || *d == '-')
                {
                    chars.next();
                }
                let spec = chars.next().unwrap_or('\n');
                self.fmt_one_spec(spec, &mut out, args, &mut argi, locals);
            } else {
                out.push(c);
            }
        }
        // Trailing args without format specifiers.
        while argi < args.len() {
            let v = self.eval_expr(&args[argi], None);
            argi += 1;
            out.push_str(&v.display("h"));
        }
        out
    }

    /// Expand one `%`-format specifier, consuming the next argument for the
    /// value-taking specs (`%m` is hierarchical-name only, unknown specs
    /// pass through literally).
    fn fmt_one_spec(
        &mut self,
        spec: char,
        out: &mut String,
        args: &[Expr],
        argi: &mut usize,
        locals: Option<&Vec<Value>>,
    ) {
        match spec {
            '%' => out.push('%'),
            'h' | 'x' | 'd' | 'b' | 'o' | 'c' | 's' | 't' | 'v' => {
                if *argi < args.len() {
                    let v = self.eval_expr(&args[*argi], locals);
                    *argi += 1;
                    match spec {
                        's' => out.push_str(&string_of(&v)),
                        // %t: time in femtoseconds scaled to the module's
                        // timescale precision (1ns/1ps: 5 ns prints 5000).
                        't' => {
                            let fs = v.to_u64().unwrap_or(0);
                            out.push_str(&(fs / self.time_precision_fs).to_string());
                        }
                        // %v: strength format — a strong bit prints St0/St1
                        // (StX/StZ for unknown/high-Z).
                        'v' => out.push_str(&strength_str(&v)),
                        _ => out.push_str(&v.display(&spec.to_string())),
                    }
                }
            }
            'f' | 'e' | 'g' => {
                if *argi < args.len() {
                    let e = &args[*argi];
                    let v = self.eval_expr(e, None);
                    *argi += 1;
                    let f = if self.expr_real(e, None) {
                        v.to_f64()
                    } else {
                        v.to_u64().map(|n| n as f64)
                    };
                    match (spec, f) {
                        ('f', Some(x)) => out.push_str(&format!("{:.6}", x)),
                        ('e', Some(x)) => out.push_str(&format!("{:e}", x)),
                        ('g', Some(x)) => out.push_str(&format!("{}", x)),
                        _ => out.push('x'),
                    }
                }
            }
            'm' => out.push_str(&self.hierarchy_name()),
            _ => {
                out.push('%');
                out.push(spec);
            }
        }
    }

    fn hierarchy_name(&self) -> String {
        let top = self
            .flat
            .scopes
            .get(self.flat.top_scope as usize)
            .filter(|scope| !scope.name.is_empty())
            .or_else(|| {
                self.flat
                    .scopes
                    .iter()
                    .find(|scope| scope.parent == Some(self.flat.top_scope))
            })
            .map(|scope| scope.name.as_str());
        let scope = self.cur_scope().unwrap_or_default();
        match (top, scope.is_empty()) {
            (Some(top), true) => top.to_string(),
            (Some(top), false) => format!("{top}.{scope}"),
            (None, false) => scope,
            (None, true) => String::new(),
        }
    }
}

/// Strength rendering for `%v` (IEEE 1800 Table 13-7): a 1-bit value
/// prints `St1`/`St0`/`StX`/`StZ`; wider values print `St` + hex.
fn strength_str(v: &Value) -> String {
    if v.width() == 1 {
        let b = v.bit(0);
        let s = match b {
            hdl_ir::value::V1 => "St1",
            hdl_ir::value::V0 => "St0",
            hdl_ir::value::VZ => "StZ",
            _ => "StX",
        };
        return s.to_string();
    }
    format!("St{}", v.display("h"))
}
