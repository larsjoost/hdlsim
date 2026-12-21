//! Control-flow suspension emission for stateful AOT processes.

use super::codegen::Codegen;
use hdl_ir::Expr;
use std::fmt::Write as _;

impl Codegen<'_> {
    pub(super) fn emit_suspend_branch(
        &mut self,
        pid: usize,
        si: usize,
        cond: &Expr,
        else_target: usize,
    ) {
        let cond = self.gen_expr(cond);
        writeln!(self.out, "                    let cond_value = {cond};")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    self.pc[{pid}] = if cond_value != 0 {{ {} }} else {{ {else_target} }};",
            si + 1
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    continue;").expect("write to String is infallible");
    }

    pub(super) fn emit_suspend_goto(&mut self, pid: usize, target: usize) {
        writeln!(self.out, "                    self.pc[{pid}] = {target};")
            .expect("write to String is infallible");
        writeln!(self.out, "                    continue;").expect("write to String is infallible");
    }

    pub(super) fn emit_suspend_case(
        &mut self,
        pid: usize,
        expr: &Expr,
        arms: &[(Vec<Expr>, usize)],
        default_target: usize,
    ) {
        let selector = self.gen_expr(expr);
        writeln!(self.out, "                    let case_sel = {selector};")
            .expect("write to String is infallible");
        if arms.is_empty() {
            writeln!(self.out, "                    let _ = case_sel;")
                .expect("write to String is infallible");
            writeln!(
                self.out,
                "                    let case_target = {default_target};"
            )
            .expect("write to String is infallible");
        } else {
            self.emit_case_arms(arms, default_target);
        }
        writeln!(
            self.out,
            "                    self.pc[{pid}] = case_target;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    continue;").expect("write to String is infallible");
    }

    pub(super) fn emit_suspend_for_cond(
        &mut self,
        pid: usize,
        cond: &Expr,
        body_target: usize,
        exit_target: usize,
    ) {
        let cond = self.gen_expr(cond);
        writeln!(self.out, "                    let cond_value = {cond};")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    let cond_target = if cond_value != 0 {{ {body_target} }} else {{ {exit_target} }};"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    self.pc[{pid}] = cond_target;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    continue;").expect("write to String is infallible");
    }

    fn emit_case_arms(&mut self, arms: &[(Vec<Expr>, usize)], default_target: usize) {
        for (i, (conds, target)) in arms.iter().enumerate() {
            let keyword = if i == 0 {
                "let case_target = if"
            } else {
                "else if"
            };
            let conds = conds
                .iter()
                .map(|c| format!("case_sel == {}", self.gen_expr(c)))
                .collect::<Vec<_>>()
                .join(" || ");
            writeln!(
                self.out,
                "                    {keyword} {conds} {{ {target} }}"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                    else {{ {default_target} }};")
            .expect("write to String is infallible");
    }
}
