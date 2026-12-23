//! SVA-lite assertion emission with non-stopping failure semantics.

use super::codegen::Codegen;
use hdl_ir::Expr;
use std::fmt::Write as _;

impl Codegen<'_> {
    pub(super) fn emit_sva_assert(&mut self, args: &[Expr], pad: &str) {
        let expr = args
            .first()
            .expect("sva assertion arguments validated by check_caps");
        let condition = self.gen_expr(expr);
        let expression = format!("{expr:?}");
        let scope = if self.current_scope.is_empty() {
            String::new()
        } else {
            format!(" (at {})", self.current_scope)
        };
        let format = "[error] assertion failed at t={}: {}{}";
        self.uses_sva = true;
        writeln!(self.out, "{pad}if ({condition}) == 0 {{").expect("write to String is infallible");
        let inner = format!("{pad}    ");
        writeln!(
            self.out,
            "{inner}println!({format:?}, Self::hdl_time(self.time), {expression:?}, {scope:?});"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{inner}self.exit_code = 1;").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub(super) fn emit_sva_helper(&mut self) {
        if !self.uses_sva {
            return;
        }
        self.out.push_str(
            r#"impl Sim {
    fn hdl_time(fs: u64) -> String {
        let units = [
            (1_000_000_000_000_000, "s"),
            (1_000_000_000_000, "ms"),
            (1_000_000_000, "us"),
            (1_000_000, "ns"),
            (1_000, "ps"),
        ];
        for (div, unit) in units {
            if fs >= div {
                let mut value = format!("{:.3}", fs as f64 / div as f64);
                if value.contains('.') {
                    while value.ends_with('0') {
                        value.pop();
                    }
                    if value.ends_with('.') {
                        value.pop();
                    }
                }
                return format!("{value}{unit}");
            }
        }
        format!("{fs}fs")
    }
}

"#,
        );
    }
}
