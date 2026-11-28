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
            'h' | 'x' | 'd' | 'b' | 'o' | 'c' | 's' | 't' => {
                if *argi < args.len() {
                    let v = self.eval_expr(&args[*argi], locals);
                    *argi += 1;
                    match spec {
                        's' => out.push_str(&string_of(&v)),
                        't' => out.push_str(&v.display("d")),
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
            'm' => out.push_str("<hier>"),
            _ => {
                out.push('%');
                out.push(spec);
            }
        }
    }
}
