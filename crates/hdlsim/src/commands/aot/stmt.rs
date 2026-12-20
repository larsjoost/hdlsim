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
            Stmt::Case {
                expr,
                items,
                default,
                ..
            } => self.emit_case(expr, items, default.as_deref(), indent, &pad),
            Stmt::SysCall { name, args, .. } => self.emit_syscall(name, args, &pad),
            _ => {
                writeln!(self.out, "{pad}// unsupported").expect("write to String is infallible");
            }
        }
    }

    fn emit_assign(&mut self, lhs: &Expr, rhs: &Expr, nba: bool, pad: &str) {
        let rhs_code = self.gen_expr(rhs);
        match lhs {
            Expr::Sig(sid) => {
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
            Expr::Sel { e, msb, lsb } => {
                self.emit_assign_sel(e, msb, lsb, &rhs_code, nba, pad);
            }
            Expr::Idx { e, i } => {
                self.emit_assign_idx(e, i, &rhs_code, nba, pad);
            }
            Expr::Concat(parts) => {
                self.emit_assign_concat(parts, &rhs_code, nba, pad);
            }
            _ => {
                writeln!(self.out, "{pad}// unsupported lhs")
                    .expect("write to String is infallible");
            }
        }
    }

    /// Find the base signal ID and bit offset for an LHS expression.
    /// Returns (sig_id, lsb_offset, width) for Sel/Idx, or the signal for Sig.
    fn lhs_base_sig(&self, e: &Expr) -> Option<(u32, u128, u128)> {
        match e {
            Expr::Sig(sid) => Some((*sid, 0, 0)),
            Expr::Sel { e, msb, lsb } => {
                let (sid, base_off, _) = self.lhs_base_sig(e)?;
                let l = self.const_eval(lsb)?;
                let m = self.const_eval(msb)?;
                Some((sid, base_off + l, m - l + 1))
            }
            Expr::Idx { e, i } => {
                let (sid, base_off, _) = self.lhs_base_sig(e)?;
                let idx = self.const_eval(i)?;
                Some((sid, base_off + idx, 1))
            }
            _ => None,
        }
    }

    fn emit_assign_sel(
        &mut self,
        e: &Expr,
        msb: &Expr,
        lsb: &Expr,
        rhs_code: &str,
        nba: bool,
        pad: &str,
    ) {
        let ty = self.ty;
        let Some((sid, offset, width)) = self.lhs_base_sig(&Expr::Sel {
            e: Box::new(e.clone()),
            msb: Box::new(msb.clone()),
            lsb: Box::new(lsb.clone()),
        }) else {
            writeln!(self.out, "{pad}// unsupported sel lhs")
                .expect("write to String is infallible");
            return;
        };
        if width >= 128 {
            writeln!(self.out, "{pad}// sel lhs too wide").expect("write to String is infallible");
            return;
        }
        let mask = (1u128 << width) - 1;
        let shifted_mask = mask << offset;
        if nba {
            writeln!(
                self.out,
                "{pad}let old = self.sig_nba[{sid}].unwrap_or(self.sig[{sid}]);"
            )
            .expect("write to String is infallible");
            writeln!(
                self.out,
                "{pad}self.sig_nba[{sid}] = Some((old & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {offset}));"
            )
            .expect("write to String is infallible");
        } else {
            writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
                .expect("write to String is infallible");
            writeln!(
                self.out,
                "{pad}self.sig[{sid}] = (self.sig[{sid}] & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {offset});"
            )
            .expect("write to String is infallible");
        }
    }

    fn emit_assign_idx(&mut self, e: &Expr, i: &Expr, rhs_code: &str, nba: bool, pad: &str) {
        let ty = self.ty;
        let Some((sid, offset, _)) = self.lhs_base_sig(&Expr::Idx {
            e: Box::new(e.clone()),
            i: Box::new(i.clone()),
        }) else {
            writeln!(self.out, "{pad}// unsupported idx lhs")
                .expect("write to String is infallible");
            return;
        };
        let bit_mask = 1u128 << offset;
        if nba {
            writeln!(
                self.out,
                "{pad}let old = self.sig_nba[{sid}].unwrap_or(self.sig[{sid}]);"
            )
            .expect("write to String is infallible");
            writeln!(
                self.out,
                "{pad}self.sig_nba[{sid}] = Some((old & !{bit_mask}{ty}) | (({rhs_code} & 1{ty}) << {offset}));"
            )
            .expect("write to String is infallible");
        } else {
            writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
                .expect("write to String is infallible");
            writeln!(
                self.out,
                "{pad}self.sig[{sid}] = (self.sig[{sid}] & !{bit_mask}{ty}) | (({rhs_code} & 1{ty}) << {offset});"
            )
            .expect("write to String is infallible");
        }
    }

    fn emit_assign_concat(&mut self, parts: &[Expr], rhs_code: &str, nba: bool, pad: &str) {
        // For {a, b} = value: a gets the high bits, b gets the low bits.
        // Compute each part's width and assign sequentially from MSB.
        let ty = self.ty;
        let widths: Vec<usize> = parts.iter().map(|p| self.expr_width(p)).collect();
        let total: usize = widths.iter().sum();
        let mut offset = total;
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        let inner_pad = format!("{pad}    ");
        writeln!(self.out, "{inner_pad}let concat_val: {ty} = {rhs_code};")
            .expect("write to String is infallible");
        for (part, &w) in parts.iter().zip(widths.iter()) {
            offset -= w;
            let part_rhs = if offset == 0 {
                "concat_val".to_string()
            } else {
                format!("(concat_val >> {offset})")
            };
            let mask = if w >= 128 {
                format!("{}::MAX", ty)
            } else {
                format!("{} {ty}", (1u128 << w) - 1)
            };
            let masked_rhs = format!("({part_rhs} & {mask})");
            self.emit_assign_expr_str(part, &masked_rhs, nba, &inner_pad);
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
        let _ = ty;
    }

    /// Emit an assignment where the RHS is already a code string.
    fn emit_assign_expr_str(&mut self, lhs: &Expr, rhs_code: &str, nba: bool, pad: &str) {
        match lhs {
            Expr::Sig(sid) => {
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
            Expr::Sel { e, msb, lsb } => {
                self.emit_assign_sel(e, msb, lsb, rhs_code, nba, pad);
            }
            Expr::Idx { e, i } => {
                self.emit_assign_idx(e, i, rhs_code, nba, pad);
            }
            _ => {
                writeln!(self.out, "{pad}// unsupported concat part lhs")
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

    fn emit_case(
        &mut self,
        expr: &Expr,
        items: &[(Vec<Expr>, Stmt)],
        default: Option<&Stmt>,
        indent: usize,
        pad: &str,
    ) {
        let ty = self.ty;
        let sel_code = self.gen_expr(expr);
        // Use a block-scoped temporary for the selector value.
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        let inner_pad = format!("{pad}    ");
        writeln!(self.out, "{inner_pad}let case_sel: {ty} = {sel_code};")
            .expect("write to String is infallible");

        for (i, (conds, body)) in items.iter().enumerate() {
            let keyword = if i == 0 { "if" } else { "} else if" };
            let cond_codes: Vec<String> = conds
                .iter()
                .map(|c| {
                    let cc = self.gen_expr(c);
                    format!("case_sel == {cc}")
                })
                .collect();
            let combined = cond_codes.join(" || ");
            writeln!(self.out, "{inner_pad}{keyword} {combined} {{")
                .expect("write to String is infallible");
            self.emit_stmt(body, indent + 2);
        }

        if !items.is_empty() {
            if let Some(d) = default {
                writeln!(self.out, "{inner_pad}}} else {{").expect("write to String is infallible");
                self.emit_stmt(d, indent + 2);
            }
            writeln!(self.out, "{inner_pad}}}").expect("write to String is infallible");
        } else if let Some(d) = default {
            self.emit_stmt(d, indent + 1);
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

    /// Evaluate a constant expression to a u128 value. Returns None if
    /// the expression is not compile-time constant.
    pub fn const_eval(&self, e: &Expr) -> Option<u128> {
        match e {
            Expr::Lit(v) => Some(super::codegen::value_to_u128(v)),
            Expr::Un { op, e } => {
                let val = self.const_eval(e)?;
                match op {
                    UnOp::BNot => Some(!val),
                    UnOp::Neg => Some(val.wrapping_neg()),
                    UnOp::Not => Some(u128::from(val == 0)),
                    _ => Some(val),
                }
            }
            Expr::Bin { op, l, r } => {
                let lv = self.const_eval(l)?;
                let rv = self.const_eval(r)?;
                match op {
                    BinOp::Add => Some(lv.wrapping_add(rv)),
                    BinOp::Sub => Some(lv.wrapping_sub(rv)),
                    BinOp::Mul => Some(lv.wrapping_mul(rv)),
                    BinOp::BAnd => Some(lv & rv),
                    BinOp::BOr => Some(lv | rv),
                    BinOp::BXor => Some(lv ^ rv),
                    BinOp::Eq | BinOp::EqStrict => Some(u128::from(lv == rv)),
                    BinOp::Ne | BinOp::NeStrict => Some(u128::from(lv != rv)),
                    BinOp::Lt => Some(u128::from(lv < rv)),
                    BinOp::Le => Some(u128::from(lv <= rv)),
                    BinOp::Gt => Some(u128::from(lv > rv)),
                    BinOp::Ge => Some(u128::from(lv >= rv)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Compute the bit width of an expression for masking purposes.
    pub fn expr_width(&self, e: &Expr) -> usize {
        match e {
            Expr::Sig(sid) => self.flat.signals[*sid as usize].width,
            Expr::Lit(v) => v.width(),
            Expr::Un { e, .. } => self.expr_width(e),
            Expr::Bin { l, r, .. } => self.expr_width(l).max(self.expr_width(r)),
            Expr::Cond { t, e, .. } => self.expr_width(t).max(self.expr_width(e)),
            Expr::Concat(parts) => parts.iter().map(|p| self.expr_width(p)).sum(),
            Expr::Sel { msb, lsb, .. } => match (self.const_eval(msb), self.const_eval(lsb)) {
                (Some(m), Some(l)) => (m - l + 1) as usize,
                _ => 64,
            },
            Expr::Idx { .. } => 1,
            Expr::Replicate { count, e } => match self.const_eval(count) {
                Some(n) => n as usize * self.expr_width(e),
                None => 64,
            },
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
            Expr::Cond { c, t, e } => {
                let cond = self.gen_expr(c);
                let then = self.gen_expr(t);
                let els = self.gen_expr(e);
                format!("if {cond} != 0 {{ {then} }} else {{ {els} }}")
            }
            Expr::Concat(parts) => self.gen_concat(parts),
            Expr::Sel { e, msb, lsb } => self.gen_sel(e, msb, lsb),
            Expr::Idx { e, i } => self.gen_idx(e, i),
            Expr::Replicate { count, e } => self.gen_replicate(count, e),
            _ => format!("0{ty}"),
        }
    }

    fn gen_concat(&self, parts: &[Expr]) -> String {
        let ty = self.ty;
        let mut result = String::new();
        let widths: Vec<usize> = parts.iter().map(|p| self.expr_width(p)).collect();
        for (i, part) in parts.iter().enumerate() {
            let code = self.gen_expr(part);
            let shift: usize = widths[i + 1..].iter().sum();
            if i == 0 {
                result = if shift == 0 {
                    code
                } else {
                    format!("({code} << {shift})")
                };
            } else if shift == 0 {
                result = format!("{result} | {code}");
            } else {
                result = format!("{result} | ({code} << {shift})");
            }
        }
        if result.is_empty() {
            format!("0{ty}")
        } else {
            result
        }
    }

    fn gen_sel(&self, e: &Expr, msb: &Expr, lsb: &Expr) -> String {
        let ty = self.ty;
        let inner = self.gen_expr(e);
        match (self.const_eval(msb), self.const_eval(lsb)) {
            (Some(m), Some(l)) => {
                let width = m - l + 1;
                if width >= 128 {
                    format!("({inner} >> {l})")
                } else {
                    let mask = (1u128 << width) - 1;
                    format!("(({inner} >> {l}) & {mask}{ty})")
                }
            }
            _ => format!("0{ty}"),
        }
    }

    fn gen_idx(&self, e: &Expr, i: &Expr) -> String {
        let ty = self.ty;
        let inner = self.gen_expr(e);
        match self.const_eval(i) {
            Some(idx) => format!("(({inner} >> {idx}) & 1{ty})"),
            None => format!("(({inner} >> {}) & 1{ty})", self.gen_expr(i)),
        }
    }

    fn gen_replicate(&self, count: &Expr, e: &Expr) -> String {
        let ty = self.ty;
        let inner = self.gen_expr(e);
        let w = self.expr_width(e);
        match self.const_eval(count) {
            Some(n) if n > 0 && w > 0 => {
                let n = n as usize;
                let mut result = format!("({inner})");
                for i in 1..n {
                    result = format!("{result} | (({inner}) << {})", i * w);
                }
                result
            }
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
