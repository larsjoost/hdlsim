//! Statement emission: IR statement nodes → Rust code strings.

use super::codegen::Codegen;
use hdl_ir::{Expr, Stmt};
use std::fmt::Write as _;

impl Codegen<'_> {
    /// Emit a spanned statement: resolve the span to a `file:line: `
    /// prefix, emit the inner statement, then restore the previous prefix.
    fn emit_spanned(&mut self, inner: &Stmt, span: hdl_syntax::source::Span, indent: usize) {
        let saved_loc = std::mem::replace(
            &mut self.current_loc,
            format!("{}: ", crate::commands::span_loc(self.db, span)),
        );
        self.emit_stmt(inner, indent);
        self.current_loc = saved_loc;
    }

    pub fn emit_stmt(&mut self, s: &Stmt, indent: usize) {
        let pad = "    ".repeat(indent);
        match s {
            Stmt::Spanned { inner, span } => self.emit_spanned(inner, *span, indent),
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
            Stmt::SysCall { name, args, shapes } => self.emit_syscall(name, args, shapes, &pad),
            Stmt::ExprStmt(e) => {
                let code = self.gen_expr(e);
                writeln!(self.out, "{pad}let _ = {code};").expect("write to String is infallible");
            }
            Stmt::Return(e) => {
                super::funcall::emit_func_return(self, e, &pad);
            }
            _ => {
                writeln!(self.out, "{pad}// unsupported").expect("write to String is infallible");
            }
        }
    }

    fn mask_assign_rhs(&self, rhs_code: String, width: usize) -> String {
        if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({rhs_code}) & {mask}")
        } else {
            rhs_code
        }
    }

    pub(super) fn emit_assign(&mut self, lhs: &Expr, rhs: &Expr, nba: bool, pad: &str) {
        if self.emit_wide_whole_assign(lhs, rhs, nba, pad) {
            return;
        }
        let rhs_code = self.gen_expr(rhs);
        match lhs {
            Expr::Sig(sid) => {
                if super::funcall::emit_slot_assign(self, *sid, &rhs_code, pad) {
                    return;
                }
                let width = self.sig_total_width(*sid);
                let masked_rhs = self.mask_assign_rhs(rhs_code, width);
                if !nba && self.force_sigs.contains(sid) {
                    self.emit_forced_blocking(*sid, &masked_rhs, pad);
                } else if !nba && self.pca.has_target(*sid) {
                    let x_code = if self.aot_4state() {
                        self.gen_expr_x_masked(rhs, width)
                    } else {
                        "0".to_string()
                    };
                    self.emit_pca_blocking(*sid, &masked_rhs, &x_code, pad);
                } else if nba {
                    writeln!(self.out, "{pad}self.sig_nba[{sid}] = Some({masked_rhs});")
                        .expect("write to String is infallible");
                    self.emit_nba_x_stage(*sid, rhs, width, pad);
                } else if !self.emit_edge_blocking_write(*sid, &masked_rhs, pad) {
                    writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
                        .expect("write to String is infallible");
                    self.emit_sig_prev_x_snapshot(*sid, pad);
                    writeln!(self.out, "{pad}self.sig[{sid}] = {masked_rhs};")
                        .expect("write to String is infallible");
                    self.emit_sig_x_write(*sid, rhs, width, pad);
                }
            }
            Expr::Sel { e, msb, lsb } => {
                self.emit_assign_sel(e, msb, lsb, &rhs_code, nba, pad);
            }
            Expr::Idx { e, i } => {
                self.emit_assign_idx(e, i, rhs, &rhs_code, nba, pad);
            }
            Expr::Concat(parts) => {
                self.emit_assign_concat(parts, rhs, &rhs_code, nba, pad);
            }
            _ => {
                writeln!(self.out, "{pad}// unsupported lhs")
                    .expect("write to String is infallible");
            }
        }
    }

    fn emit_if(&mut self, cond: &Expr, then: &Stmt, els: Option<&Stmt>, indent: usize, pad: &str) {
        let cond_code = self.gen_if_condition(cond);
        if self.aot_4state() {
            let x_code = self.gen_expr_x_masked(cond, self.expr_width(cond));
            writeln!(self.out, "{pad}if ({x_code}) == 0 && ({cond_code}) != 0 {{")
                .expect("write to String is infallible");
        } else {
            writeln!(self.out, "{pad}if {cond_code} != 0 {{")
                .expect("write to String is infallible");
        }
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

    fn emit_syscall(&mut self, name: &str, args: &[Expr], shapes: &[hdl_ir::ShapeBind], pad: &str) {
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
            "readmemh" => self.emit_readmem(args, false, pad),
            "readmemb" => self.emit_readmem(args, true, pad),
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
            _ => {
                // User procedure call: resolve the name and emit the call.
                let arg_real = |arg: &Expr| super::real::expr_is_real(self.flat, arg);
                if let Some(idx) =
                    super::funcall::lookup::resolve_call(self.flat, name, args, &arg_real)
                {
                    if super::funcall::supported_procedure(self.flat, idx) {
                        super::funcall::proc::emit_proc_call(self, idx, args, shapes, pad);
                    }
                }
            }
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
    /// severity]. Matches the interpreter's transcript format:
    /// error/failure print `{loc}[{sev}] assertion failed at t={time}: {msg}`;
    /// warning/note print `{loc}[{sev}] {msg}` (no "assertion failed").
    /// Severity "failure" stops the sim with exit code 1; anything else
    /// only prints (LRM 10.2 note/warning/error continue). All output goes
    /// to stdout like the interpreter's transcript observer.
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
        self.emit_assert_message(args, &severity, &inner);
        if severity == "failure" {
            writeln!(self.out, "{inner}self.exit_code = 1;")
                .expect("write to String is infallible");
            writeln!(self.out, "{inner}self.finished = true;")
                .expect("write to String is infallible");
            writeln!(self.out, "{inner}return;").expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_assert_message(&mut self, args: &[Expr], severity: &str, inner: &str) {
        let loc = self.current_loc.clone();
        let sev = if severity.is_empty() {
            "note"
        } else {
            severity
        };
        let is_error = matches!(sev, "error" | "failure");
        self.uses_sva = true;
        let msg = args.get(1).and_then(super::expr::lit_string);
        match (args.get(1), msg) {
            (Some(msg_expr), None) => {
                let code = self.report_message_code(msg_expr);
                writeln!(self.out, "{inner}let msg = {code};")
                    .expect("write to String is infallible");
                self.emit_assert_print(inner, &loc, sev, is_error, "msg");
            }
            (_, Some(msg)) if msg.is_empty() => {
                self.emit_assert_print(inner, &loc, sev, is_error, "\"\"");
            }
            (_, Some(msg)) => {
                let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"");
                self.emit_assert_print(inner, &loc, sev, is_error, &format!("\"{escaped}\""));
            }
            _ => {
                self.emit_assert_print(inner, &loc, sev, is_error, "\"\"");
            }
        }
    }

    /// Emit the println! for an assert message. Error/failure severities
    /// include the "assertion failed at t={time}: " prefix; warning/note
    /// print just the message (matching the interpreter's systask_assert).
    fn emit_assert_print(
        &mut self,
        inner: &str,
        loc: &str,
        sev: &str,
        is_error: bool,
        msg_code: &str,
    ) {
        if is_error {
            let format = format!("{loc}[{sev}] assertion failed at t={{}}: {{}}");
            writeln!(
                self.out,
                "{inner}println!({format:?}, Self::hdl_time(self.time), {msg_code});"
            )
            .expect("write to String is infallible");
        } else {
            let format = format!("{loc}[{sev}] {{}}");
            writeln!(self.out, "{inner}println!({format:?}, {msg_code});")
                .expect("write to String is infallible");
        }
    }

    fn emit_report(&mut self, args: &[Expr], pad: &str) {
        let loc = self.current_loc.clone();
        let Some(msg_expr) = args.first() else {
            let format = format!("{loc}[note]");
            writeln!(self.out, "{pad}println!({format:?});")
                .expect("write to String is infallible");
            return;
        };
        let msg = self.report_message_code(msg_expr);
        match args.get(1) {
            None => {
                let format = format!("{loc}[note] {{}}");
                writeln!(self.out, "{pad}println!({format:?}, {msg});")
                    .expect("write to String is infallible");
            }
            Some(sev_expr) => match super::expr::lit_string(sev_expr) {
                Some(severity) => {
                    let severity = severity.to_ascii_lowercase();
                    let format = format!("{loc}[{severity}] {{}}");
                    writeln!(self.out, "{pad}println!({format:?}, {msg});")
                        .expect("write to String is infallible");
                    if severity == "failure" {
                        self.emit_report_failure(pad);
                    }
                }
                None => {
                    let severity = self.emit_dynamic_severity(sev_expr, pad);
                    let format = format!("{loc}[{{}}] {{}}");
                    writeln!(self.out, "{pad}println!({format:?}, {severity}, {msg});")
                        .expect("write to String is infallible");
                    writeln!(self.out, "{pad}if {severity} == \"failure\" {{")
                        .expect("write to String is infallible");
                    self.emit_report_failure(&format!("{pad}    "));
                    writeln!(self.out, "{pad}}}").expect("write to String is infallible");
                }
            },
        }
    }

    /// Emit the runtime severity match (kernel `MessageSeverity::from_name`
    /// on the lowercased string, defaulting to note) and return the
    /// generated binding's name.
    fn emit_dynamic_severity(&mut self, sev_expr: &Expr, pad: &str) -> String {
        let code = self.gen_expr(sev_expr);
        let width = self.expr_width(sev_expr);
        self.uses_string.set(true);
        writeln!(
            self.out,
            "{pad}let severity = match Self::hdl_string(({code}) as u128, {width}).to_ascii_lowercase().as_str() {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}    \"warning\" => \"warning\", \"error\" => \"error\", \"failure\" => \"failure\", _ => \"note\""
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{pad}}};").expect("write to String is infallible");
        "severity".into()
    }

    fn emit_report_failure(&mut self, pad: &str) {
        writeln!(self.out, "{pad}self.exit_code = 1;").expect("write to String is infallible");
        writeln!(self.out, "{pad}self.finished = true;").expect("write to String is infallible");
        writeln!(self.out, "{pad}return;").expect("write to String is infallible");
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
}
