//! Statement and expression emission: IR nodes → Rust code strings.

use super::codegen::Codegen;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Stmt};
use std::fmt::Write as _;

impl Codegen<'_> {
    pub fn emit_stmt(&mut self, s: &Stmt, indent: usize) {
        let pad = "    ".repeat(indent);
        match s {
            Stmt::Spanned { inner, .. } => self.emit_stmt(inner, indent),
            Stmt::Null => {}
            Stmt::Block(ss) => {
                for s in ss {
                    self.emit_stmt(s, indent);
                }
            }
            Stmt::Assign { lhs, rhs, nba } => self.emit_assign(lhs, rhs, *nba, &pad),
            Stmt::If { cond, then, els } => self.emit_if(cond, then, els.as_deref(), indent, &pad),
            Stmt::SysCall { name, args, .. } => self.emit_syscall(name, args, &pad),
            _ => {
                writeln!(self.out, "{pad}// unsupported").expect("write to String is infallible");
            }
        }
    }

    fn emit_assign(&mut self, lhs: &Expr, rhs: &Expr, nba: bool, pad: &str) {
        if let Expr::Sig(sid) = lhs {
            let rhs_code = self.gen_expr(rhs);
            if nba {
                writeln!(self.out, "{pad}self.sig_nba[{sid}] = Some({rhs_code});")
                    .expect("write to String is infallible");
            } else {
                writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}self.sig[{sid}] = {rhs_code};")
                    .expect("write to String is infallible");
            }
        }
    }

    fn emit_if(&mut self, cond: &Expr, then: &Stmt, els: Option<&Stmt>, indent: usize, pad: &str) {
        let cond_code = self.gen_expr(cond);
        writeln!(self.out, "{pad}if {cond_code} != 0 {{").expect("write to String is infallible");
        self.emit_stmt(then, indent + 1);
        if let Some(e) = els {
            writeln!(self.out, "{pad}}} else {{").expect("write to String is infallible");
            self.emit_stmt(e, indent + 1);
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_syscall(&mut self, name: &str, args: &[Expr], pad: &str) {
        match name {
            "finish" => {
                writeln!(self.out, "{pad}self.finished = true;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}return;").expect("write to String is infallible");
            }
            "display" => self.emit_display(args, false, pad),
            "error" => {
                self.emit_display(args, true, pad);
                writeln!(self.out, "{pad}self.exit_code = 1;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}self.finished = true;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}return;").expect("write to String is infallible");
            }
            "__repeat_load" => self.emit_repeat_load(args, pad),
            _ => {}
        }
    }

    fn emit_repeat_load(&mut self, args: &[Expr], pad: &str) {
        let count_code = self.gen_expr(&args[0]);
        let idx = match &args[1] {
            Expr::Lit(v) => v.to_u64().unwrap_or(0) as usize,
            _ => 0,
        };
        writeln!(self.out, "{pad}self.repeat_counts[{idx}] = {count_code};")
            .expect("write to String is infallible");
    }
    /// Emit a $display/$error call. Prints raw u64 values space-separated.
    fn emit_display(&mut self, args: &[Expr], is_error: bool, pad: &str) {
        let macro_name = if is_error { "eprintln" } else { "println" };
        if let Some((rust_fmt, arg_offset)) = super::fmt::detect_format(args) {
            let parts: Vec<String> = args[arg_offset..]
                .iter()
                .map(|a| self.gen_expr(a))
                .collect();
            if parts.is_empty() {
                writeln!(self.out, "{pad}{macro_name}!(\"{rust_fmt}\");")
                    .expect("write to String is infallible");
            } else {
                writeln!(
                    self.out,
                    "{pad}{macro_name}!(\"{rust_fmt}\", {});",
                    parts.join(", ")
                )
                .expect("write to String is infallible");
            }
            return;
        }
        // No format string: print args space-separated.
        let parts: Vec<String> = args.iter().map(|a| self.gen_expr(a)).collect();
        if parts.is_empty() {
            writeln!(self.out, "{pad}{macro_name}!(\"\");").expect("write to String is infallible");
        } else {
            writeln!(
                self.out,
                "{pad}{macro_name}!(\"{{}}\", {});",
                parts.join(", ")
            )
            .expect("write to String is infallible");
        }
    }

    /// Compute the bit width of an expression for masking purposes.
    pub fn expr_width(&self, e: &Expr) -> usize {
        match e {
            Expr::Sig(sid) => self.flat.signals[*sid as usize].width,
            Expr::Lit(v) => v.width(),
            Expr::Un { e, .. } => self.expr_width(e),
            Expr::Bin { l, r, .. } => self.expr_width(l).max(self.expr_width(r)),
            _ => 64,
        }
    }

    pub fn gen_expr(&self, e: &Expr) -> String {
        let ty = self.ty;
        match e {
            Expr::Lit(v) => format!("{}{ty}", super::codegen::value_to_u128(v)),
            Expr::Sig(sid) => format!("self.sig[{sid}]"),
            Expr::Un { op, e } => self.gen_un(*op, e),
            Expr::Bin { op, l, r } => self.gen_bin(*op, l, r),
            _ => format!("0{ty}"),
        }
    }

    fn gen_un(&self, op: UnOp, e: &Expr) -> String {
        let inner = self.gen_expr(e);
        let ty = self.ty;
        match op {
            UnOp::BNot => {
                let width = self.expr_width(e);
                if width >= 128 {
                    format!("!{inner}")
                } else {
                    format!("(!{inner}) & {}{ty}", (1u128 << width) - 1)
                }
            }
            UnOp::Neg => format!("({inner}).wrapping_neg()"),
            UnOp::Not => format!("{ty}::from({inner} == 0)"),
            _ => inner,
        }
    }

    fn gen_bin(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        let ty = self.ty;
        match op {
            BinOp::Add => format!("{lhs}.wrapping_add({rhs})"),
            BinOp::Sub => format!("{lhs}.wrapping_sub({rhs})"),
            BinOp::Mul => format!("{lhs}.wrapping_mul({rhs})"),
            BinOp::BAnd => format!("{lhs} & {rhs}"),
            BinOp::BOr => format!("{lhs} | {rhs}"),
            BinOp::BXor => format!("{lhs} ^ {rhs}"),
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({lhs} != {rhs})"),
            BinOp::Lt => format!("{ty}::from({lhs} < {rhs})"),
            BinOp::Le => format!("{ty}::from({lhs} <= {rhs})"),
            BinOp::Gt => format!("{ty}::from({lhs} > {rhs})"),
            BinOp::Ge => format!("{ty}::from({lhs} >= {rhs})"),
            BinOp::LogAnd => format!("{ty}::from({lhs} != 0 && {rhs} != 0)"),
            BinOp::LogOr => format!("{ty}::from({lhs} != 0 || {rhs} != 0)"),
            _ => lhs,
        }
    }
}
