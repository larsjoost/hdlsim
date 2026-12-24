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
            Stmt::AssignDelayed {
                lhs,
                rhs,
                delay,
                transport,
            } => self.emit_delayed_assign(lhs, rhs, delay, *transport, &pad),
            Stmt::ProcContAssign { lhs, rhs } => self.emit_pca_assign(lhs, rhs, &pad),
            Stmt::Deassign { lhs } => self.emit_pca_deassign(lhs, &pad),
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
            Stmt::Break { depth } => self.emit_loop_control(*depth, false, &pad),
            Stmt::Continue { depth } => self.emit_loop_control(*depth, true, &pad),
            Stmt::SysCall { name, args, .. } => self.emit_syscall(name, args, &pad),
            Stmt::Return(e) => {
                if let Some(names) = &self.func_slot_names {
                    let code = self.gen_expr(e);
                    writeln!(self.out, "{pad}{} = {code};", names[0])
                        .expect("write to String is infallible");
                    writeln!(self.out, "{pad}return {};", names[0])
                        .expect("write to String is infallible");
                }
            }
            _ => {
                writeln!(self.out, "{pad}// unsupported").expect("write to String is infallible");
            }
        }
    }

    pub(super) fn emit_assign(&mut self, lhs: &Expr, rhs: &Expr, nba: bool, pad: &str) {
        let rhs_code = self.gen_expr(rhs);
        match lhs {
            Expr::Sig(sid) => {
                if let Some(names) = &self.func_slot_names {
                    let idx = *sid as usize;
                    if idx < names.len() {
                        writeln!(self.out, "{pad}{} = {rhs_code};", names[idx])
                            .expect("write to String is infallible");
                        return;
                    }
                }
                let width = self.sig_total_width(*sid);
                let masked_rhs = if width < 128 {
                    let mask = (1u128 << width) - 1;
                    format!("({rhs_code}) & {mask}")
                } else {
                    rhs_code.clone()
                };
                if !nba && self.force_sigs.contains(sid) {
                    self.emit_forced_blocking(*sid, &masked_rhs, pad);
                } else if nba {
                    writeln!(self.out, "{pad}self.sig_nba[{sid}] = Some({masked_rhs});")
                        .expect("write to String is infallible");
                } else if !self.emit_edge_blocking_write(*sid, &masked_rhs, pad) {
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
            "finish" | "stop" => self.emit_finish(pad),
            "force" | "release" => self.emit_force_release(name, args, pad),
            _ if name == hdl_ir::internal_names::FUNC_ENV_FINISH => self.emit_env_finish(args, pad),
            "assert" => self.emit_assert(args, pad),
            "sva_assert" => self.emit_sva_assert(args, pad),
            "report" => self.emit_report(args, pad),
            "display" => self.emit_display(args, false, true, pad),
            "write" => self.emit_display(args, false, false, pad),
            "monitor" => self.emit_monitor(pad),
            "writememh" => self.emit_writemem(args, false, pad),
            "writememb" => self.emit_writemem(args, true, pad),
            "error" => self.emit_display(args, true, true, pad),
            "fatal" => {
                self.emit_display(args, true, true, pad);
                writeln!(self.out, "{pad}self.exit_code = 1;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}self.finished = true;")
                    .expect("write to String is infallible");
                writeln!(self.out, "{pad}return;").expect("write to String is infallible");
            }
            "warning" | "info" => self.emit_display(args, true, true, pad),
            _ if name == hdl_ir::internal_names::AOT_REPEAT_LOAD => {
                self.emit_repeat_load(args, pad)
            }
            _ => {}
        }
    }

    fn emit_finish(&mut self, pad: &str) {
        writeln!(self.out, "{pad}self.finished = true;").expect("write to String is infallible");
        writeln!(self.out, "{pad}return;").expect("write to String is infallible");
    }

    fn emit_env_finish(&mut self, args: &[Expr], pad: &str) {
        if let Some(status) = args.first() {
            let status = self.gen_expr(status);
            writeln!(
                self.out,
                "{pad}self.exit_code = ((({status}) as u32) as i32) & 0xFF;"
            )
            .expect("write to String is infallible");
        }
        self.emit_finish(pad);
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
            .and_then(super::expr::lit_string)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let inner = format!("{pad}    ");
        writeln!(self.out, "{pad}if ({cond_code}) == 0 {{").expect("write to String is infallible");
        self.emit_assert_message(args, &inner);
        if severity == "failure" {
            writeln!(self.out, "{inner}self.exit_code = 1;")
                .expect("write to String is infallible");
            writeln!(self.out, "{inner}self.finished = true;")
                .expect("write to String is infallible");
            writeln!(self.out, "{inner}return;").expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_assert_message(&mut self, args: &[Expr], inner: &str) {
        let msg = args.get(1).and_then(super::expr::lit_string);
        match (args.get(1), msg) {
            (Some(msg_expr), None) => {
                let width = self.expr_width(msg_expr);
                let value = self.gen_expr(msg_expr);
                self.uses_string.set(true);
                writeln!(
                    self.out,
                    "{inner}let msg = self.hdl_string(({value}) as u128, {width});"
                )
                .expect("write to String is infallible");
                writeln!(
                    self.out,
                    "{inner}if msg.is_empty() {{ eprintln!(\"assertion failed\"); }} else {{ eprintln!(\"assertion failed: {{}}\", msg); }}"
                )
                .expect("write to String is infallible");
            }
            (_, Some(msg)) if msg.is_empty() => {
                writeln!(self.out, "{inner}eprintln!(\"assertion failed\");")
                    .expect("write to String is infallible");
            }
            (_, Some(msg)) => {
                let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"");
                writeln!(
                    self.out,
                    "{inner}eprintln!(\"assertion failed: {{}}\", \"{escaped}\");"
                )
                .expect("write to String is infallible");
            }
            _ => {
                writeln!(self.out, "{inner}eprintln!(\"assertion failed\");")
                    .expect("write to String is infallible");
            }
        }
    }

    fn emit_report(&mut self, args: &[Expr], pad: &str) {
        let Some(msg_expr) = args.first() else {
            return;
        };
        let severity = args
            .get(1)
            .and_then(super::expr::lit_string)
            .unwrap_or_else(|| "note".into())
            .to_ascii_lowercase();
        if let Some(msg) = super::expr::lit_string(msg_expr) {
            let msg = format!("{msg:?}");
            writeln!(self.out, "{pad}println!(\"[{severity}] {{}}\", {msg});")
                .expect("write to String is infallible");
        } else {
            let width = self.expr_width(msg_expr);
            let value = self.gen_expr(msg_expr);
            self.uses_string.set(true);
            writeln!(
                self.out,
                "{pad}println!(\"[{severity}] {{}}\", self.hdl_string(({value}) as u128, {width}));"
            )
            .expect("write to String is infallible");
        }
        if severity == "failure" {
            writeln!(self.out, "{pad}self.exit_code = 1;").expect("write to String is infallible");
            writeln!(self.out, "{pad}self.finished = true;")
                .expect("write to String is infallible");
            writeln!(self.out, "{pad}return;").expect("write to String is infallible");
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
    /// Evaluate a constant expression to a u128 value. Returns None if
    /// the expression is not compile-time constant.
    pub fn const_eval(&self, e: &Expr) -> Option<u128> {
        super::expr::const_eval(e)
    }

    /// Compute the bit width of an expression for masking purposes.
    /// In function-body context, `Expr::Sig(slot)` widths come from the
    /// function's slot widths rather than `flat.signals`.
    pub fn expr_width(&self, e: &Expr) -> usize {
        if let Some(widths) = &self.func_slot_widths {
            return func_expr_width(e, widths);
        }
        super::expr::expr_width(self.flat, e)
    }

    /// Signedness of an expression. In function-body context, slot
    /// references are locals (treated as unsigned in the AOT subset)
    /// rather than global signals.
    pub fn expr_signed(&self, e: &Expr) -> bool {
        if self.func_slot_widths.is_some() {
            return func_expr_signed(e);
        }
        super::check::expr_signed(self.flat, e)
    }

    pub fn gen_expr(&self, e: &Expr) -> String {
        let ty = self.ty;
        if let Some(code) = self.try_gen_expr_real(e) {
            return code;
        }
        // Compound expressions are wrapped in parens so every interpolation
        // site (gen_bin operands, assign RHS, concat parts, …) is safe:
        // without this, `~(a & b)` emitted `(!a & b)` — the operator bound
        // only to the first token of the inner expression.
        let code = match e {
            Expr::Lit(v) => return format!("{}{ty}", super::codegen::value_to_u128(v)),
            Expr::Sig(sid) => {
                if let Some(names) = &self.func_slot_names {
                    let idx = *sid as usize;
                    if idx < names.len() {
                        return names[idx].clone();
                    }
                    return format!("0{ty}");
                }
                if super::wide::is_wide(self.flat, *sid) {
                    return format!("0{ty}");
                }
                return format!("self.sig[{sid}]");
            }
            Expr::SigAttr { sig, attr } => return self.gen_sig_attr(*sig, attr),
            Expr::Call { name, args, .. } if super::expr::is_current_time_call(name, args) => {
                return format!("self.time as {ty}");
            }
            Expr::Call { name, args, .. }
                if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 =>
            {
                return self.gen_const_idx(args);
            }
            Expr::Call { name, args, .. } => {
                if let Some(idx) = super::funcall::find_function(self.flat, name, args.len()) {
                    return super::funcall::gen_call(self, idx, args);
                }
                return format!("0{ty}");
            }
            Expr::Un { op, e } => self.gen_un(*op, e),
            Expr::Bin { op, l, r } => self.gen_bin(*op, l, r),
            Expr::Signed(e) => self.gen_expr(e),
            Expr::ToString { e, .. } => self.gen_tostring_char(e),
            Expr::Rising(e) => self.gen_edge(e, true),
            Expr::Falling(e) => self.gen_edge(e, false),
            Expr::Prev(e) => self.gen_prev(e),
            Expr::ToInt(e) => {
                let signed = self.expr_signed(e);
                self.gen_resize(e, 32, signed)
            }
            Expr::Resize { e, width, signed } => self.gen_resize(e, *width, *signed),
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
            Expr::Stream { e, slice } => self.gen_stream(e, *slice),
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
        if let Some(code) = self.gen_const_idx_sel(e, msb, lsb) {
            return code;
        }
        if let Expr::Idx { e: idx_e, i } = e {
            if let Expr::Sig(sid) = &**idx_e {
                if let Some(code) = self.gen_wide_const_mem_sel(*sid, i, msb, lsb) {
                    return code;
                }
            }
        }
        if let Expr::Sig(sid) = e {
            if let Some(widx) = self.wide_index(*sid) {
                if let (Some(m), Some(l)) = (self.const_eval(msb), self.const_eval(lsb)) {
                    let width = m - l + 1;
                    return format!("self.wide_read({widx}, {l}, {width})");
                }
            }
        }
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
            _ => {
                self.uses_dynamic_sel.set(true);
                let inner_width = self.expr_width(e);
                let msb = self.gen_expr(msb);
                let lsb = self.gen_expr(lsb);
                format!("self.hdl_sel({inner}, {msb}, {lsb}, {inner_width})")
            }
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
            UnOp::Neg => super::expr::mask_width(
                self.ty,
                format!("({inner}).wrapping_neg()"),
                self.expr_width(e),
            ),
            UnOp::Not => format!("{ty}::from({inner} == 0)"),
            UnOp::Pos => inner,
            UnOp::Abs => self.gen_abs(e, &inner),
            UnOp::RedAnd
            | UnOp::RedNand
            | UnOp::RedOr
            | UnOp::RedNor
            | UnOp::RedXor
            | UnOp::RedXnor => self.gen_reduction(op, &inner, self.expr_width(e)),
        }
    }

    fn gen_abs(&self, e: &Expr, inner: &str) -> String {
        let ty = self.ty;
        let width = self.expr_width(e).max(1);
        if width > 64 {
            let code = format!(
                "{{ let value = ({inner}) as u64; (value as i64).unsigned_abs() as u128 }}"
            );
            return super::expr::mask_width(ty, code, width);
        }
        let mask = if width == 64 && ty == "u64" {
            "u64::MAX".to_string()
        } else {
            format!("{}{ty}", (1u128 << width) - 1)
        };
        let sign = format!("{}{ty}", 1u128 << (width - 1));
        format!(
            "{{ let value = ({inner}) & {mask}; if value & {sign} != 0 {{ value.wrapping_neg() & {mask} }} else {{ value }} }}"
        )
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
        if let Some(code) = self.try_gen_bin_real_compare(op, l, r) {
            return code;
        }
        if matches!(op, BinOp::EqM | BinOp::NeM) {
            return self.gen_matching_eq(op, l, r);
        }
        if matches!(op, BinOp::LtM | BinOp::LeM | BinOp::GtM | BinOp::GeM) {
            return self.gen_matching_rel(op, l, r);
        }
        if matches!(op, BinOp::LogAnd | BinOp::LogOr) {
            return self.gen_bin_compare(op, l, r);
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            return self.gen_bin_shift(op, l, r);
        }
        if op == BinOp::Sar {
            return self.gen_bin_sar(l, r);
        }
        if matches!(op, BinOp::Rol | BinOp::Ror) {
            return self.gen_bin_rotate(op, l, r);
        }
        if op == BinOp::Pow {
            return self.gen_bin_pow(l, r);
        }
        let l_signed = self.expr_signed(l);
        let r_signed = self.expr_signed(r);
        if l_signed || r_signed {
            return self.gen_bin_signed(op, l, r, l_signed, r_signed);
        }
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem | BinOp::Mod => {
                self.gen_bin_arith(op, l, r)
            }
            BinOp::Shl | BinOp::Shr => self.gen_bin_shift(op, l, r),
            BinOp::BAnd | BinOp::BOr | BinOp::BXor | BinOp::BNand | BinOp::BNor | BinOp::BXnor => {
                self.gen_bin_bitwise(op, l, r)
            }
            BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::LogAnd
            | BinOp::LogOr => self.gen_bin_compare(op, l, r),
            _ => unreachable!("binop rejected by check_binop: {op:?}"),
        }
    }
}

/// Expression width in function-body context: `Expr::Sig(slot)` reads the
/// width from the function's slot table rather than `flat.signals`.
fn func_expr_width(e: &Expr, widths: &[usize]) -> usize {
    match e {
        Expr::Lit(v) => v.width(),
        Expr::Sig(slot) => widths.get(*slot as usize).copied().unwrap_or(1).max(1),
        Expr::Signed(e) | Expr::Prev(e) => func_expr_width(e, widths),
        Expr::Rising(_) | Expr::Falling(_) => 1,
        Expr::Un { e, .. } => func_expr_width(e, widths),
        Expr::Bin { op, l, r } => {
            let wl = func_expr_width(l, widths);
            let wr = func_expr_width(r, widths);
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                wl.max(1)
            } else if *op == BinOp::Mul {
                wl.saturating_add(wr).saturating_add(1).max(1)
            } else {
                wl.max(wr).max(1)
            }
        }
        Expr::Cond { t, e, .. } => {
            func_expr_width(t, widths).max(func_expr_width(e, widths))
        }
        Expr::ToInt(_) => 32,
        Expr::Resize { width, .. } => *width,
        Expr::Concat(parts) => parts.iter().map(|p| func_expr_width(p, widths)).sum(),
        Expr::Sel { e, .. } | Expr::Idx { e, .. } | Expr::Stream { e, .. } => {
            func_expr_width(e, widths).max(1)
        }
        _ => 64,
    }
}

/// Expression signedness in function-body context: slot references are
/// locals and treated as unsigned in the AOT function subset.
fn func_expr_signed(e: &Expr) -> bool {
    match e {
        Expr::Signed(_) => true,
        Expr::Sig(_) => false,
        Expr::Un { e, .. } => func_expr_signed(e),
        Expr::Bin { op, l, r } => {
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                func_expr_signed(l)
            } else {
                func_expr_signed(l) && func_expr_signed(r)
            }
        }
        Expr::Resize { signed, e, .. } => *signed || func_expr_signed(e),
        Expr::Stream { e, .. } => func_expr_signed(e),
        _ => false,
    }
}
