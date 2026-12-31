//! Delta-cycle edge expressions and their per-signal history tracking.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Sens, SigId, Stmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) fn collect_signals(flat: &Flat) -> Vec<SigId> {
    let mut sigs = BTreeSet::new();
    for assign in &flat.assigns {
        collect_expr(&assign.lhs, &mut sigs);
        collect_expr(&assign.rhs, &mut sigs);
    }
    for proc in &flat.procs {
        if let Sens::List(edges) = &proc.sens {
            for edge in edges {
                if let Some(cond) = &edge.iff {
                    collect_expr(cond, &mut sigs);
                }
            }
        }
        collect_stmt(&proc.body, &mut sigs);
    }
    sigs.into_iter().collect()
}

fn collect_expr(e: &Expr, out: &mut BTreeSet<SigId>) {
    match e {
        Expr::Rising(inner) | Expr::Falling(inner) | Expr::Prev(inner) => {
            if let Expr::Sig(sid) = &**inner {
                out.insert(*sid);
            }
            collect_expr(inner, out);
        }
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::Stream { e, .. }
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. } => collect_expr(e, out),
        Expr::Bin { l, r, .. } => {
            collect_expr(l, out);
            collect_expr(r, out);
        }
        Expr::Cond { c, t, e } => {
            collect_expr(c, out);
            collect_expr(t, out);
            collect_expr(e, out);
        }
        Expr::Call { args, shapes, .. } => collect_args(args, shapes, out),
        Expr::Concat(parts) => {
            for part in parts {
                collect_expr(part, out);
            }
        }
        Expr::Sel { e, msb, lsb } => {
            collect_expr(e, out);
            collect_expr(msb, out);
            collect_expr(lsb, out);
        }
        Expr::Idx { e, i } => {
            collect_expr(e, out);
            collect_expr(i, out);
        }
        Expr::Replicate { count, e } => {
            collect_expr(count, out);
            collect_expr(e, out);
        }
        _ => {}
    }
}

fn collect_args(args: &[Expr], shapes: &[hdl_ir::ShapeBind], out: &mut BTreeSet<SigId>) {
    for arg in args {
        collect_expr(arg, out);
    }
    for shape in shapes {
        collect_expr(&shape.lo, out);
        collect_expr(&shape.asc, out);
    }
}

fn collect_stmt(s: &Stmt, out: &mut BTreeSet<SigId>) {
    match s {
        Stmt::Spanned { inner, .. } => collect_stmt(inner, out),
        Stmt::Block(ss) => {
            for s in ss {
                collect_stmt(s, out);
            }
        }
        Stmt::If { cond, then, els } => {
            collect_expr(cond, out);
            collect_stmt(then, out);
            if let Some(e) = els {
                collect_stmt(e, out);
            }
        }
        Stmt::Case { .. } => collect_case_stmt(s, out),
        Stmt::Assign { rhs, .. } | Stmt::ProcContAssign { rhs, .. } => collect_expr(rhs, out),
        Stmt::AssignDelayed { rhs, delay, .. } => {
            collect_expr(rhs, out);
            collect_expr(delay, out);
        }
        Stmt::Delay { stmt, .. } => collect_stmt(stmt, out),
        Stmt::Wait { sens, body } => {
            collect_edges(sens, out);
            collect_stmt(body, out);
        }
        Stmt::WaitUntil { .. } => collect_wait_until_stmt(s, out),
        Stmt::Repeat { count, body } => {
            collect_expr(count, out);
            collect_stmt(body, out);
        }
        Stmt::For { .. } => collect_for_stmt(s, out),
        Stmt::SysCall { args, shapes, .. } => collect_args(args, shapes, out),
        Stmt::Return(e) => collect_expr(e, out),
        Stmt::ExprStmt(e) | Stmt::Deassign { lhs: e } => collect_expr(e, out),
        _ => {}
    }
}

fn collect_case_stmt(s: &Stmt, out: &mut BTreeSet<SigId>) {
    let Stmt::Case {
        expr,
        items,
        default,
        ..
    } = s
    else {
        return;
    };
    collect_expr(expr, out);
    for (choices, body) in items {
        for choice in choices {
            collect_expr(choice, out);
        }
        collect_stmt(body, out);
    }
    if let Some(d) = default {
        collect_stmt(d, out);
    }
}

fn collect_wait_until_stmt(s: &Stmt, out: &mut BTreeSet<SigId>) {
    let Stmt::WaitUntil {
        cond,
        sens,
        timeout,
    } = s
    else {
        return;
    };
    if let Some(c) = cond {
        collect_expr(c, out);
    }
    collect_edges(sens, out);
    if let Some(t) = timeout {
        collect_expr(t, out);
    }
}

fn collect_for_stmt(s: &Stmt, out: &mut BTreeSet<SigId>) {
    let Stmt::For {
        init,
        cond,
        step,
        body,
    } = s
    else {
        return;
    };
    collect_stmt(init, out);
    collect_expr(cond, out);
    collect_stmt(step, out);
    collect_stmt(body, out);
}

fn collect_edges(edges: &[hdl_ir::Edge], out: &mut BTreeSet<SigId>) {
    for edge in edges {
        if let Some(cond) = &edge.iff {
            collect_expr(cond, out);
        }
    }
}

pub(super) fn false_default_if_condition(cond: &Expr) -> bool {
    !crate::commands::run_options().aot_4state && negated_complex_edge_operand(cond).is_some()
}

fn negated_complex_edge_operand(cond: &Expr) -> Option<&Expr> {
    let Expr::Un {
        op: UnOp::Not | UnOp::BNot,
        e: inner,
    } = cond
    else {
        return None;
    };
    match inner.as_ref() {
        Expr::Rising(operand) | Expr::Falling(operand)
            if !matches!(operand.as_ref(), Expr::Sig(_)) && pure_bitwise_operand(operand) =>
        {
            Some(operand)
        }
        _ => negated_complex_edge_operand(inner),
    }
}

pub(super) fn check_if_condition(flat: &Flat, cond: &Expr) -> Result<(), String> {
    if !crate::commands::run_options().aot_4state {
        if let Some(operand) = negated_complex_edge_operand(cond) {
            return super::check::check_expr(flat, operand);
        }
    }
    let (Expr::Rising(e) | Expr::Falling(e)) = cond else {
        return super::check::check_expr(flat, cond);
    };
    if matches!(e.as_ref(), Expr::Sig(_)) || crate::commands::run_options().aot_4state {
        return super::check::check_expr(flat, cond);
    }
    if !pure_bitwise_operand(e) {
        return Err("edge expression on complex operand".into());
    }
    super::check::check_expr(flat, e)
}

fn pure_bitwise_operand(e: &Expr) -> bool {
    match e {
        Expr::Sig(_) => true,
        Expr::Lit(value) => value.is_known() && !value.real,
        Expr::Bin {
            op: BinOp::BAnd | BinOp::BOr | BinOp::BXor,
            l,
            r,
        } => pure_bitwise_operand(l) && pure_bitwise_operand(r),
        _ => false,
    }
}

pub(super) fn check_operand(flat: &Flat, e: &Expr, allow_wide: bool) -> Result<(), String> {
    let Expr::Sig(sid) = e else {
        if crate::commands::run_options().aot_4state {
            return super::check::check_expr(flat, e);
        }
        return Err("edge expression on complex operand".into());
    };
    let signal = flat
        .signals
        .get(*sid as usize)
        .ok_or_else(|| "edge expression signal id".to_string())?;
    if super::wide::is_wide(flat, *sid) {
        if allow_wide {
            return Ok(());
        }
        return Err("edge expression on unsupported storage".into());
    }
    if signal.kind == hdl_ir::SigKind::Real {
        return Err("edge expression on real signal".into());
    }
    super::check::check_expr(flat, e)
}

pub(super) fn check_writes(flat: &Flat, edge_sigs: &[SigId]) -> Result<(), String> {
    for assign in &flat.assigns {
        check_lhs_writes(&assign.lhs, edge_sigs)?;
    }
    for proc in &flat.procs {
        check_stmt_writes(&proc.body, edge_sigs)?;
    }
    Ok(())
}

fn check_stmt_writes(s: &Stmt, edge_sigs: &[SigId]) -> Result<(), String> {
    match s {
        Stmt::Assign { lhs, .. }
        | Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => check_lhs_writes(lhs, edge_sigs)?,
        Stmt::Spanned { inner, .. } => check_stmt_writes(inner, edge_sigs)?,
        Stmt::Block(ss) => {
            for s in ss {
                check_stmt_writes(s, edge_sigs)?;
            }
        }
        Stmt::If { then, els, .. } => {
            check_stmt_writes(then, edge_sigs)?;
            if let Some(e) = els {
                check_stmt_writes(e, edge_sigs)?;
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                check_stmt_writes(body, edge_sigs)?;
            }
            if let Some(d) = default {
                check_stmt_writes(d, edge_sigs)?;
            }
        }
        Stmt::Delay { stmt, .. } => check_stmt_writes(stmt, edge_sigs)?,
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => {
            check_stmt_writes(body, edge_sigs)?;
        }
        Stmt::For {
            init, step, body, ..
        } => {
            check_stmt_writes(init, edge_sigs)?;
            check_stmt_writes(step, edge_sigs)?;
            check_stmt_writes(body, edge_sigs)?;
        }
        _ => {}
    }
    Ok(())
}

fn check_lhs_writes(lhs: &Expr, edge_sigs: &[SigId]) -> Result<(), String> {
    if matches!(lhs, Expr::Sig(_)) {
        return Ok(());
    }
    let mut roots = Vec::new();
    lhs.collect_driven(&mut roots);
    if roots.iter().any(|sid| edge_sigs.contains(sid)) {
        // Partial writes on edge signals: NBA writes are captured at commit
        // time in the runloop. Blocking writes need capture at the write site.
        if crate::commands::run_options().aot_4state {
            return Ok(());
        }
        return Err("edge expression on partially written signal".into());
    }
    Ok(())
}

impl Codegen<'_> {
    pub(super) fn emit_edge_fields(&mut self) {
        if self.edge_sigs.is_empty() {
            return;
        }
        let n = self.flat.signals.len();
        let ty = self.ty;
        writeln!(self.out, "    sig_edge_prev: [{ty}; {n}],")
            .expect("write to String is infallible");
        writeln!(self.out, "    sig_evt: [u64; {n}],").expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "    #[allow(dead_code)]").expect("write to String is infallible");
            writeln!(self.out, "    sig_edge_prev_x: [{ty}; {n}],")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_edge_ctor(&mut self) {
        if self.edge_sigs.is_empty() {
            return;
        }
        let n = self.flat.signals.len();
        writeln!(self.out, "            sig_edge_prev: sig,")
            .expect("write to String is infallible");
        writeln!(self.out, "            sig_evt: [0; {n}],")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "            sig_edge_prev_x: sig_x,")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_edge_blocking_write(&mut self, sid: SigId, value: &str, pad: &str) -> bool {
        if !self.edge_sigs.contains(&sid) {
            return false;
        }
        writeln!(self.out, "{pad}let edge_value = {value};")
            .expect("write to String is infallible");
        self.emit_edge_capture_if(sid, "edge_value", pad);
        writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, pad);
        writeln!(self.out, "{pad}self.sig[{sid}] = edge_value;")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{pad}self.sig_x[{sid}] = 0;")
                .expect("write to String is infallible");
        }
        true
    }

    pub(super) fn emit_edge_capture_if(&mut self, sid: SigId, value: &str, pad: &str) {
        if !self.edge_sigs.contains(&sid) {
            return;
        }
        writeln!(self.out, "{pad}if self.sig[{sid}] != {value} {{")
            .expect("write to String is infallible");
        self.emit_edge_capture(sid, &format!("{pad}    "));
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub(super) fn emit_edge_capture(&mut self, sid: SigId, pad: &str) {
        if !self.edge_sigs.contains(&sid) {
            return;
        }
        writeln!(
            self.out,
            "{pad}self.sig_edge_prev[{sid}] = self.sig[{sid}];"
        )
        .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(
                self.out,
                "{pad}self.sig_edge_prev_x[{sid}] = self.sig_x[{sid}];"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}self.sig_evt[{sid}] = self.cur_gen;")
            .expect("write to String is infallible");
    }

    pub(super) fn emit_edge_capture_dynamic_if(&mut self, value: &str, pad: &str) {
        if self.edge_sigs.is_empty() {
            return;
        }
        let patterns = self
            .edge_sigs
            .iter()
            .map(SigId::to_string)
            .collect::<Vec<_>>()
            .join(" | ");
        writeln!(self.out, "{pad}if matches!(sid, {patterns}) {{")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}    if self.sig[sid] != {value} {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        self.sig_edge_prev[sid] = self.sig[sid];"
        )
        .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(
                self.out,
                "{pad}        self.sig_edge_prev_x[sid] = self.sig_x[sid];"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}        self.sig_evt[sid] = self.cur_gen;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}    }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub(super) fn gen_if_condition(&self, cond: &Expr) -> String {
        if false_default_if_condition(cond) {
            format!("0{}", self.ty)
        } else {
            self.gen_expr(cond)
        }
    }

    pub(super) fn gen_edge(&self, e: &Expr, rising: bool) -> String {
        let Expr::Sig(sid) = e else {
            return format!("0{}", self.ty);
        };
        if let Some(code) = self.gen_wide_edge(*sid, rising) {
            return code;
        }
        let (prev, cur) = if rising { (0, 1) } else { (1, 0) };
        // Interpreter semantics (hdl-sim signal.rs eval_edge): an edge
        // fires only when cur and prev are EXACT known states — any
        // metavalue in either blocks the edge. The 2-state condition
        // below compares values only; under --aot-4state the sidecar X
        // masks add the known-ness conditions, fixing spurious edges
        // from uninitialized (X) history, e.g. a no-init clock whose
        // first toggle is U->1 (no edge) rather than 0->1 (edge).
        let known = if self.aot_4state() {
            format!(" && self.sig_x[{sid}] == 0 && self.sig_edge_prev_x[{sid}] == 0")
        } else {
            String::new()
        };
        format!(
            "{}::from(self.cur_gen.saturating_sub(self.sig_evt[{sid}]) <= 1 && self.sig_edge_prev[{sid}] == {prev} && self.sig[{sid}] == {cur}{known})",
            self.ty
        )
    }

    pub(super) fn gen_prev(&self, e: &Expr) -> String {
        let Expr::Sig(sid) = e else {
            unreachable!("edge operand rejected by check_caps")
        };
        format!("self.sig_edge_prev[{sid}]")
    }
}
