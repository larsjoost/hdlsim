//! Control-flow suspension emission for stateful AOT processes.

use super::check::has_loop_control;
use super::codegen::{Codegen, Segment, Suspend};
use hdl_ir::{Expr, Stmt};
use std::fmt::Write as _;

pub(super) struct ForParts<'a> {
    pub(super) init: &'a Stmt,
    pub(super) cond: &'a Expr,
    pub(super) step: &'a Stmt,
    pub(super) body: &'a Stmt,
}

impl Codegen<'_> {
    pub(super) fn emit_loop_control(&mut self, depth: u32, continuing: bool, pad: &str) {
        let target = if depth as usize <= self.loop_labels.len() {
            let idx = self.loop_labels.len() - depth as usize;
            if continuing {
                self.loop_labels[idx].1.clone()
            } else {
                self.loop_labels[idx].0.clone()
            }
        } else {
            let keyword = if continuing { "continue" } else { "break" };
            writeln!(self.out, "{pad}// {keyword} outside loop")
                .expect("write to String is infallible");
            return;
        };
        writeln!(self.out, "{pad}break {target};").expect("write to String is infallible");
    }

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

impl Codegen<'_> {
    pub(super) fn flatten_for(
        &self,
        parts: ForParts<'_>,
        segments: &mut Vec<Segment>,
        current: &mut Vec<Stmt>,
        repeat_idx: &mut usize,
    ) {
        self.flatten_into(parts.init, segments, current, repeat_idx);
        self.flatten_push(segments, current, Suspend::None);
        let cond_segment = segments.len();
        self.flatten_push(
            segments,
            current,
            Suspend::ForCond {
                cond: parts.cond.clone(),
                body_target: usize::MAX,
                exit_target: usize::MAX,
            },
        );
        let body_target = segments.len();
        self.flatten_into(parts.body, segments, current, repeat_idx);
        let body_goto = segments.len();
        self.flatten_push(segments, current, Suspend::Goto(usize::MAX));
        let step_target = segments.len();
        current.push(parts.step.clone());
        self.flatten_push(segments, current, Suspend::Goto(cond_segment));
        let exit_target = segments.len();
        segments[body_goto].suspend = Suspend::Goto(step_target);
        lower_loop_control(
            segments,
            body_target,
            body_goto + 1,
            exit_target,
            step_target,
        );
        match &mut segments[cond_segment].suspend {
            Suspend::ForCond {
                body_target: body_slot,
                exit_target: exit_slot,
                ..
            } => {
                *body_slot = body_target;
                *exit_slot = exit_target;
            }
            _ => unreachable!("flatten_for pushes a ForCond segment"),
        }
    }

    pub(super) fn flatten_repeat(
        &self,
        count: &Expr,
        body: &Stmt,
        segments: &mut Vec<Segment>,
        current: &mut Vec<Stmt>,
        repeat_idx: &mut usize,
    ) {
        let idx = *repeat_idx;
        *repeat_idx += 1;
        current.push(Stmt::SysCall {
            name: hdl_ir::internal_names::AOT_REPEAT_LOAD.into(),
            args: vec![
                count.clone(),
                Expr::Lit(hdl_ir::Value::from_u64(64, idx as u64)),
            ],
            shapes: vec![],
        });
        self.flatten_push(segments, current, Suspend::None);
        let body_start = segments.len();
        self.flatten_into(body, segments, current, repeat_idx);
        if !has_loop_control(body) {
            self.flatten_push(segments, current, repeat_back(body_start, idx));
            return;
        }
        let body_goto = segments.len();
        self.flatten_push(segments, current, Suspend::Goto(usize::MAX));
        let back_target = segments.len();
        self.flatten_push(segments, current, repeat_back(body_start, idx));
        let exit_target = segments.len();
        segments[body_goto].suspend = Suspend::Goto(back_target);
        lower_loop_control(
            segments,
            body_start,
            back_target + 1,
            exit_target,
            back_target,
        );
    }
}

fn repeat_back(target: usize, count_idx: usize) -> Suspend {
    Suspend::RepeatBack { target, count_idx }
}

fn lower_loop_control(
    segments: &mut [Segment],
    start: usize,
    end: usize,
    break_target: usize,
    continue_target: usize,
) {
    for segment in &mut segments[start..end] {
        lower_segment_control(segment, break_target, continue_target);
    }
}

fn lower_segment_control(segment: &mut Segment, break_target: usize, continue_target: usize) {
    for (index, stmt) in segment.stmts.iter_mut().enumerate() {
        let target = match stmt {
            Stmt::Break { depth } => {
                if *depth > 1 {
                    *depth -= 1;
                    return;
                }
                break_target
            }
            Stmt::Continue { depth } => {
                if *depth > 1 {
                    *depth -= 1;
                    return;
                }
                continue_target
            }
            _ => continue,
        };
        segment.stmts.truncate(index);
        segment.suspend = Suspend::Goto(target);
        return;
    }
}
