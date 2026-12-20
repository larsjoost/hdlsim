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
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => self.emit_for(init, cond, step, body, indent, &pad),
            Stmt::Break { depth } => {
                let target = if *depth as usize <= self.loop_labels.len() {
                    let idx = self.loop_labels.len() - *depth as usize;
                    self.loop_labels[idx].0.clone()
                } else {
                    // No enclosing loop — emit a comment (shouldn't happen
                    // since check rejects break outside loops).
                    writeln!(self.out, "{pad}// break outside loop")
                        .expect("write to String is infallible");
                    return;
                };
                writeln!(self.out, "{pad}break {target};").expect("write to String is infallible");
            }
            Stmt::Continue { depth } => {
                let target = if *depth as usize <= self.loop_labels.len() {
                    let idx = self.loop_labels.len() - *depth as usize;
                    self.loop_labels[idx].1.clone()
                } else {
                    writeln!(self.out, "{pad}// continue outside loop")
                        .expect("write to String is infallible");
                    return;
                };
                writeln!(self.out, "{pad}break {target};").expect("write to String is infallible");
            }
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
                let width = self.flat.signals[*sid as usize].width;
                let masked_rhs = if width < 128 {
                    let mask = (1u128 << width) - 1;
                    format!("({rhs_code}) & {mask}")
                } else {
                    rhs_code.clone()
                };
                if nba {
                    writeln!(self.out, "{pad}self.sig_nba[{sid}] = Some({masked_rhs});")
                        .expect("write to String is infallible");
                } else {
                    writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
                        .expect("write to String is infallible");
                    writeln!(self.out, "{pad}self.sig[{sid}] = {masked_rhs};")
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

    fn emit_for(
        &mut self,
        init: &Stmt,
        cond: &Expr,
        step: &Stmt,
        body: &Stmt,
        indent: usize,
        pad: &str,
    ) {
        let cond_code = self.gen_expr(cond);
        let label_id = self.loop_counter;
        self.loop_counter += 1;
        let outer_label = format!("'for_outer_{label_id}");
        let body_label = format!("'for_body_{label_id}");

        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        let inner_pad = format!("{pad}    ");
        self.emit_stmt(init, indent + 1);
        writeln!(self.out, "{inner_pad}{outer_label}: loop {{")
            .expect("write to String is infallible");
        let loop_pad = format!("{inner_pad}    ");
        writeln!(self.out, "{loop_pad}if {cond_code} == 0 {{ break; }}")
            .expect("write to String is infallible");

        // Push loop context so Break/Continue inside the body emit correct targets.
        self.loop_labels
            .push((outer_label.clone(), body_label.clone()));
        writeln!(self.out, "{loop_pad}{body_label}: {{").expect("write to String is infallible");
        self.emit_stmt(body, indent + 4);
        writeln!(self.out, "{loop_pad}}}").expect("write to String is infallible");
        self.loop_labels.pop();

        self.emit_stmt(step, indent + 3);
        writeln!(self.out, "{inner_pad}}}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_syscall(&mut self, name: &str, args: &[Expr], pad: &str) {
        match name {
            "finish" | "stop" | "$env_finish" => {
                writeln!(self.out, "{pad}self.finished = true;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}return;").expect("write to String is infallible");
            }
            "assert" => self.emit_assert(args, pad),
            "display" => self.emit_display(args, false, true, pad),
            "write" => self.emit_display(args, false, false, pad),
            "error" | "fatal" => {
                self.emit_display(args, true, true, pad);
                writeln!(self.out, "{pad}self.exit_code = 1;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}self.finished = true;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}return;").expect("write to String is infallible");
            }
            "warning" | "info" => self.emit_display(args, true, true, pad),
            "__repeat_load" => self.emit_repeat_load(args, pad),
            _ => {}
        }
    }

    /// Emit a VHDL assert: fires when the condition is definitely false.
    /// Arg layout mirrors the interpreter (systask_assert): [cond, msg,
    /// severity]. Severity "failure" stops the sim with exit code 1;
    /// anything else only prints (LRM 10.2 note/warning/error continue).
    fn emit_assert(&mut self, args: &[Expr], pad: &str) {
        let Some(cond) = args.first() else {
            return;
        };
        let cond_code = self.gen_expr(cond);
        let severity = args
            .get(2)
            .and_then(lit_string)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let msg = args.get(1).and_then(lit_string).unwrap_or_default();
        let inner = format!("{pad}    ");
        writeln!(self.out, "{pad}if ({cond_code}) == 0 {{").expect("write to String is infallible");
        if msg.is_empty() {
            writeln!(self.out, "{inner}eprintln!(\"assertion failed\");")
                .expect("write to String is infallible");
        } else {
            let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"");
            writeln!(
                self.out,
                "{inner}eprintln!(\"assertion failed: {{}}\", \"{escaped}\");"
            )
            .expect("write to String is infallible");
        }
        if severity == "failure" {
            writeln!(self.out, "{inner}self.exit_code = 1;")
                .expect("write to String is infallible");
            writeln!(self.out, "{inner}self.finished = true;")
                .expect("write to String is infallible");
            writeln!(self.out, "{inner}return;").expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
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
    /// Emit a $display/$write/$error call. Prints raw u64 values space-separated.
    fn emit_display(&mut self, args: &[Expr], is_error: bool, newline: bool, pad: &str) {
        let macro_name = match (is_error, newline) {
            (true, true) => "eprintln",
            (true, false) => "eprint",
            (false, true) => "println",
            (false, false) => "print",
        };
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
        // Compound expressions are wrapped in parens so every interpolation
        // site (gen_bin operands, assign RHS, concat parts, …) is safe:
        // without this, `~(a & b)` emitted `(!a & b)` — the operator bound
        // only to the first token of the inner expression.
        let code = match e {
            Expr::Lit(v) => return format!("{}{ty}", super::codegen::value_to_u128(v)),
            Expr::Sig(sid) => return format!("self.sig[{sid}]"),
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
            _ => return format!("0{ty}"),
        };
        format!("({code})")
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
            UnOp::Pos => inner,
            UnOp::RedAnd
            | UnOp::RedNand
            | UnOp::RedOr
            | UnOp::RedNor
            | UnOp::RedXor
            | UnOp::RedXnor => self.gen_reduction(op, &inner, self.expr_width(e)),
            _ => unreachable!("unop rejected by check_unop: {op:?}"),
        }
    }

    /// Reduction operators (`&sig`, `|sig`, `^sig` and inverses). The
    /// operand is masked to its expression width first: intermediate
    /// values can carry garbage above their nominal width.
    fn gen_reduction(&self, op: UnOp, inner: &str, width: usize) -> String {
        let ty = self.ty;
        let (masked, full) = if width >= 128 {
            (inner.to_string(), format!("{ty}::MAX"))
        } else {
            let mask = (1u128 << width) - 1;
            (format!("({inner}) & {mask}{ty}"), format!("{mask}{ty}"))
        };
        match op {
            UnOp::RedAnd => format!("{ty}::from({masked} == {full})"),
            UnOp::RedNand => format!("{ty}::from({masked} != {full})"),
            UnOp::RedOr => format!("{ty}::from({masked} != 0)"),
            UnOp::RedNor => format!("{ty}::from({masked} == 0)"),
            UnOp::RedXor => format!("{ty}::from(({masked}).count_ones() % 2 == 1)"),
            UnOp::RedXnor => format!("{ty}::from(({masked}).count_ones() % 2 == 0)"),
            _ => unreachable!("not a reduction op: {op:?}"),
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
            // Div/rem by zero stops the sim like the interpreter (math
            // fault); the helpers are emitted by emit_math_helpers.
            BinOp::Div => {
                self.uses_divrem.set(true);
                format!("self.hdl_div({lhs}, {rhs})")
            }
            BinOp::Rem | BinOp::Mod => {
                self.uses_divrem.set(true);
                format!("self.hdl_rem({lhs}, {rhs})")
            }
            // The try_from guard: a huge shift amount must not truncate
            // when cast to u32 (2^40 as u32 == 0 would shift by 0).
            BinOp::Shl => format!(
                "({lhs}).checked_shl(u32::try_from({rhs}).unwrap_or(u32::MAX)).unwrap_or(0{ty})"
            ),
            BinOp::Shr => format!(
                "({lhs}).checked_shr(u32::try_from({rhs}).unwrap_or(u32::MAX)).unwrap_or(0{ty})"
            ),
            BinOp::BAnd => format!("{lhs} & {rhs}"),
            BinOp::BOr => format!("{lhs} | {rhs}"),
            BinOp::BXor => format!("{lhs} ^ {rhs}"),
            BinOp::BNand | BinOp::BNor | BinOp::BXnor => {
                let w = self.expr_width(l).max(self.expr_width(r));
                let inner = match op {
                    BinOp::BNand => format!("!({lhs} & {rhs})"),
                    BinOp::BNor => format!("!({lhs} | {rhs})"),
                    _ => format!("!({lhs} ^ {rhs})"),
                };
                if w >= 128 {
                    inner
                } else {
                    let mask = (1u128 << w) - 1;
                    format!("({inner}) & {mask}{ty}")
                }
            }
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({lhs} != {rhs})"),
            BinOp::Lt => format!("{ty}::from({lhs} < {rhs})"),
            BinOp::Le => format!("{ty}::from({lhs} <= {rhs})"),
            BinOp::Gt => format!("{ty}::from({lhs} > {rhs})"),
            BinOp::Ge => format!("{ty}::from({lhs} >= {rhs})"),
            BinOp::LogAnd => format!("{ty}::from({lhs} != 0 && {rhs} != 0)"),
            BinOp::LogOr => format!("{ty}::from({lhs} != 0 || {rhs} != 0)"),
            _ => unreachable!("binop rejected by check_binop: {op:?}"),
        }
    }
}

/// Decode a string literal (ASCII bytes packed MSB-first) to a String.
fn lit_string(e: &Expr) -> Option<String> {
    let Expr::Lit(v) = e else {
        return None;
    };
    let n = v.width() / 8;
    if n == 0 || n > 16 {
        return None;
    }
    let x = super::codegen::value_to_u128(v);
    let bytes = &x.to_be_bytes()[16 - n..];
    Some(
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_string(),
    )
}
