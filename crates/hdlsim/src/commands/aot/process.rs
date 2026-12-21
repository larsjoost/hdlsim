//! Process emission: stateless functions and stateful state machines.

use super::check::has_suspension;
use super::codegen::{Codegen, Segment, Suspend, WaitUntilSpec};
use hdl_ir::elab::FlatProc;
use hdl_ir::{EdgeKind, Expr, ProcKind, Stmt};
use std::fmt::Write as _;

impl Codegen<'_> {
    pub fn emit_processes(&mut self) {
        let mut repeat_idx = 0;
        for (pid, proc) in self.flat.procs.iter().enumerate() {
            if has_suspension(&proc.body) {
                self.emit_stateful(pid, proc, &mut repeat_idx);
            } else {
                self.emit_stateless(pid, proc);
            }
        }
    }

    fn emit_stateless(&mut self, pid: usize, proc: &FlatProc) {
        writeln!(self.out, "// Process {pid}: {} (stateless)", proc.origin)
            .expect("write to String is infallible");
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    #[inline(always)]").expect("write to String is infallible");
        writeln!(self.out, "    fn proc{pid}_step(&mut self) {{")
            .expect("write to String is infallible");
        self.emit_stmt(&proc.body, 2);
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_stateful(&mut self, pid: usize, proc: &FlatProc, repeat_idx: &mut usize) {
        writeln!(self.out, "// Process {pid}: {} (stateful)", proc.origin)
            .expect("write to String is infallible");
        let segments = self.flatten(&proc.body, repeat_idx);
        let is_always = matches!(proc.kind, ProcKind::Always);
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    #[inline(always)]").expect("write to String is infallible");
        writeln!(self.out, "    fn proc{pid}_step(&mut self) {{")
            .expect("write to String is infallible");
        writeln!(self.out, "        loop {{").expect("write to String is infallible");
        writeln!(self.out, "            match self.pc[{pid}] {{")
            .expect("write to String is infallible");
        for (si, seg) in segments.iter().enumerate() {
            self.emit_segment(pid, si, seg, &segments, is_always);
        }
        writeln!(self.out, "                _ => return,").expect("write to String is infallible");
        writeln!(self.out, "            }}").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_segment(
        &mut self,
        pid: usize,
        si: usize,
        seg: &Segment,
        all: &[Segment],
        is_always: bool,
    ) {
        writeln!(self.out, "                {si} => {{").expect("write to String is infallible");
        for stmt in &seg.stmts {
            self.emit_stmt(stmt, 5);
        }
        self.emit_suspend(pid, si, &seg.suspend, all.len(), is_always);
        writeln!(self.out, "                }}").expect("write to String is infallible");
    }

    fn emit_suspend(
        &mut self,
        pid: usize,
        si: usize,
        suspend: &Suspend,
        n_seg: usize,
        is_always: bool,
    ) {
        match suspend {
            Suspend::None => self.emit_suspend_none(pid, si, n_seg, is_always),
            Suspend::Delay(fs) => self.emit_suspend_delay(pid, si, *fs, n_seg, is_always),
            Suspend::Wait(edges) => self.emit_suspend_wait(pid, si, edges, n_seg, is_always),
            Suspend::WaitUntil(spec) => self.emit_suspend_wait_until(pid, si, spec),
            Suspend::WaitUntilCheck(spec) => {
                self.emit_suspend_wait_until_check(pid, si, spec, n_seg, is_always)
            }
            Suspend::Branch { cond, else_target } => {
                self.emit_suspend_branch(pid, si, cond, *else_target)
            }
            Suspend::Goto(target) => self.emit_suspend_goto(pid, *target),
            Suspend::Case {
                expr,
                arms,
                default_target,
            } => self.emit_suspend_case(pid, expr, arms, *default_target),
            Suspend::RepeatBack { target, count_idx } => {
                self.emit_suspend_repeat_back(pid, si, *target, *count_idx)
            }
        }
    }

    fn next_pc(&self, si: usize, n_seg: usize, is_always: bool) -> usize {
        if si + 1 < n_seg {
            si + 1
        } else if is_always {
            0
        } else {
            si
        }
    }

    fn emit_suspend_none(&mut self, pid: usize, si: usize, n_seg: usize, is_always: bool) {
        if si + 1 < n_seg {
            writeln!(self.out, "                    self.pc[{pid}] = {};", si + 1)
                .expect("write to String is infallible");
            writeln!(self.out, "                    continue;")
                .expect("write to String is infallible");
        } else if is_always {
            writeln!(self.out, "                    self.pc[{pid}] = 0;")
                .expect("write to String is infallible");
            writeln!(self.out, "                    continue;")
                .expect("write to String is infallible");
        } else {
            writeln!(self.out, "                    return;")
                .expect("write to String is infallible");
        }
    }

    fn emit_suspend_branch(&mut self, pid: usize, si: usize, cond: &Expr, else_target: usize) {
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

    fn emit_suspend_goto(&mut self, pid: usize, target: usize) {
        writeln!(self.out, "                    self.pc[{pid}] = {target};")
            .expect("write to String is infallible");
        writeln!(self.out, "                    continue;").expect("write to String is infallible");
    }

    fn emit_suspend_case(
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

    fn emit_suspend_delay(
        &mut self,
        pid: usize,
        si: usize,
        fs: u64,
        n_seg: usize,
        is_always: bool,
    ) {
        let next = self.next_pc(si, n_seg, is_always);
        writeln!(self.out, "                    let wake = self.time + {fs};")
            .expect("write to String is infallible");
        let event = if self.has_wait_until {
            format!("Event::Resume({pid})")
        } else {
            pid.to_string()
        };
        writeln!(
            self.out,
            "                    self.events.entry(wake).or_default().push({event});"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    self.pc[{pid}] = {next};")
            .expect("write to String is infallible");
        writeln!(self.out, "                    return;").expect("write to String is infallible");
    }

    fn emit_suspend_wait(
        &mut self,
        pid: usize,
        si: usize,
        edges: &[(u32, EdgeKind)],
        n_seg: usize,
        is_always: bool,
    ) {
        let next = self.next_pc(si, n_seg, is_always);
        if self.clock.is_some() {
            // Clock-driven mode: the clock loop calls this process on every
            // relevant edge. A Wait on the clock just sets the PC to the
            // resume state and returns — no wait_edges needed.
            writeln!(self.out, "                    self.pc[{pid}] = {next};")
                .expect("write to String is infallible");
            writeln!(self.out, "                    return;")
                .expect("write to String is infallible");
            return;
        }
        self.emit_wait_edges(pid, edges, "                    ");
        writeln!(self.out, "                    self.pc[{pid}] = {next};")
            .expect("write to String is infallible");
        writeln!(self.out, "                    return;").expect("write to String is infallible");
    }

    fn emit_wait_edges(&mut self, pid: usize, edges: &[(u32, EdgeKind)], pad: &str) {
        for (i, (sid, kind)) in edges.iter().enumerate() {
            let k = match kind {
                EdgeKind::Pos => 0u8,
                EdgeKind::Neg => 1u8,
                EdgeKind::Any => 2u8,
            };
            writeln!(self.out, "{pad}self.wait_edges[{pid}][{i}] = ({sid}, {k});")
                .expect("write to String is infallible");
        }
        writeln!(
            self.out,
            "{pad}self.wait_edge_len[{pid}] = {};",
            edges.len()
        )
        .expect("write to String is infallible");
    }

    fn emit_suspend_wait_until(&mut self, pid: usize, si: usize, spec: &WaitUntilSpec) {
        let timeout = spec.timeout.as_ref().map(|t| self.gen_expr(t));
        writeln!(
            self.out,
            "                    self.wait_until_state[{pid}] = WaitState::Parked;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    self.wait_timeout_gen[{pid}] += 1;"
        )
        .expect("write to String is infallible");
        self.emit_wait_edges(pid, &spec.edges, "                    ");
        if let Some(timeout) = timeout {
            writeln!(
                self.out,
                "                    let wake = self.time.saturating_add(({timeout}) as u64);"
            )
            .expect("write to String is infallible");
            writeln!(
                self.out,
                "                    self.events.entry(wake).or_default().push(Event::WaitTimeout {{ pid: {pid}, gen: self.wait_timeout_gen[{pid}] }});"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                    self.pc[{pid}] = {};", si + 1)
            .expect("write to String is infallible");
        writeln!(self.out, "                    return;").expect("write to String is infallible");
    }

    fn emit_suspend_wait_until_check(
        &mut self,
        pid: usize,
        si: usize,
        spec: &WaitUntilSpec,
        n_seg: usize,
        is_always: bool,
    ) {
        if let Some(cond) = &spec.cond {
            let cond = self.gen_expr(cond);
            writeln!(
                self.out,
                "                    if self.wait_until_state[{pid}] != WaitState::Timeout && {cond} == 0 {{"
            )
            .expect("write to String is infallible");
            self.emit_wait_edges(pid, &spec.edges, "                        ");
            writeln!(self.out, "                        return;")
                .expect("write to String is infallible");
            writeln!(self.out, "                    }}").expect("write to String is infallible");
        }
        writeln!(
            self.out,
            "                    self.wait_until_state[{pid}] = WaitState::Idle;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    self.wait_edge_len[{pid}] = 0;"
        )
        .expect("write to String is infallible");
        self.emit_suspend_none(pid, si, n_seg, is_always);
    }

    fn emit_suspend_repeat_back(&mut self, pid: usize, si: usize, target: usize, count_idx: usize) {
        writeln!(
            self.out,
            "                    if self.repeat_counts[{count_idx}] > 1 {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                        self.repeat_counts[{count_idx}] -= 1;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                        self.pc[{pid}] = {target};"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                        continue;")
            .expect("write to String is infallible");
        writeln!(self.out, "                    }}").expect("write to String is infallible");
        writeln!(self.out, "                    self.pc[{pid}] = {};", si + 1)
            .expect("write to String is infallible");
        writeln!(self.out, "                    continue;").expect("write to String is infallible");
    }

    /// Flatten a statement tree into segments separated by suspension points.
    fn flatten(&self, body: &Stmt, repeat_idx: &mut usize) -> Vec<Segment> {
        let mut segments = Vec::new();
        let mut current: Vec<Stmt> = Vec::new();
        self.flatten_into(body, &mut segments, &mut current, repeat_idx);
        segments.push(Segment {
            stmts: current,
            suspend: Suspend::None,
        });
        segments
    }

    fn flatten_into(
        &self,
        s: &Stmt,
        segments: &mut Vec<Segment>,
        current: &mut Vec<Stmt>,
        repeat_idx: &mut usize,
    ) {
        match s {
            Stmt::Spanned { inner, .. } => self.flatten_into(inner, segments, current, repeat_idx),
            Stmt::Null => {}
            Stmt::Block(ss) => {
                for s in ss {
                    self.flatten_into(s, segments, current, repeat_idx);
                }
            }
            Stmt::If { cond, then, els }
                if has_suspension(then) || els.as_deref().is_some_and(has_suspension) =>
            {
                self.flatten_if(cond, then, els.as_deref(), segments, current, repeat_idx);
            }
            Stmt::Case {
                expr,
                items,
                default,
                ..
            } if has_suspension(s) => {
                self.flatten_case(
                    expr,
                    items,
                    default.as_deref(),
                    segments,
                    current,
                    repeat_idx,
                );
            }
            Stmt::Delay { time_fs, stmt } => {
                self.flatten_push(segments, current, Suspend::Delay(*time_fs));
                self.flatten_into(stmt, segments, current, repeat_idx);
            }
            Stmt::Wait { sens, body } => {
                let edges: Vec<(u32, EdgeKind)> = sens.iter().map(|e| (e.sig, e.kind)).collect();
                self.flatten_push(segments, current, Suspend::Wait(edges));
                self.flatten_into(body, segments, current, repeat_idx);
            }
            Stmt::WaitUntil {
                cond,
                sens,
                timeout,
            } => self.flatten_wait_until(cond, sens, timeout, segments, current),
            Stmt::Repeat { count, body } => {
                self.flatten_repeat(count, body, segments, current, repeat_idx);
            }
            other => current.push(other.clone()),
        }
    }

    fn flatten_wait_until(
        &self,
        cond: &Option<Expr>,
        sens: &[hdl_ir::Edge],
        timeout: &Option<Expr>,
        segments: &mut Vec<Segment>,
        current: &mut Vec<Stmt>,
    ) {
        let spec = WaitUntilSpec {
            cond: cond.clone(),
            edges: sens.iter().map(|e| (e.sig, e.kind)).collect(),
            timeout: timeout.clone(),
        };
        self.flatten_push(segments, current, Suspend::WaitUntil(spec.clone()));
        self.flatten_push(segments, current, Suspend::WaitUntilCheck(spec));
    }

    fn flatten_push(&self, segments: &mut Vec<Segment>, current: &mut Vec<Stmt>, suspend: Suspend) {
        segments.push(Segment {
            stmts: std::mem::take(current),
            suspend,
        });
    }

    fn flatten_if(
        &self,
        cond: &Expr,
        then: &Stmt,
        els: Option<&Stmt>,
        segments: &mut Vec<Segment>,
        current: &mut Vec<Stmt>,
        repeat_idx: &mut usize,
    ) {
        let branch = segments.len();
        self.flatten_push(
            segments,
            current,
            Suspend::Branch {
                cond: cond.clone(),
                else_target: usize::MAX,
            },
        );
        self.flatten_into(then, segments, current, repeat_idx);
        let then_goto = segments.len();
        self.flatten_push(segments, current, Suspend::Goto(usize::MAX));
        let else_target = segments.len();
        if let Some(e) = els {
            self.flatten_into(e, segments, current, repeat_idx);
        }
        let else_goto = segments.len();
        self.flatten_push(segments, current, Suspend::Goto(usize::MAX));
        let join = segments.len();
        match &mut segments[branch].suspend {
            Suspend::Branch {
                else_target: slot, ..
            } => *slot = else_target,
            _ => unreachable!("flatten_if pushes a Branch segment"),
        }
        segments[then_goto].suspend = Suspend::Goto(join);
        segments[else_goto].suspend = Suspend::Goto(join);
    }

    fn flatten_case(
        &self,
        expr: &Expr,
        items: &[(Vec<Expr>, Stmt)],
        default: Option<&Stmt>,
        segments: &mut Vec<Segment>,
        current: &mut Vec<Stmt>,
        repeat_idx: &mut usize,
    ) {
        let case = segments.len();
        self.flatten_push(
            segments,
            current,
            Suspend::Case {
                expr: expr.clone(),
                arms: Vec::new(),
                default_target: usize::MAX,
            },
        );
        let mut arms = Vec::new();
        let mut gotos = Vec::new();
        for (conds, body) in items {
            arms.push((conds.clone(), segments.len()));
            self.flatten_into(body, segments, current, repeat_idx);
            gotos.push(segments.len());
            self.flatten_push(segments, current, Suspend::Goto(usize::MAX));
        }
        let default_target = segments.len();
        if let Some(d) = default {
            self.flatten_into(d, segments, current, repeat_idx);
        }
        gotos.push(segments.len());
        self.flatten_push(segments, current, Suspend::Goto(usize::MAX));
        let join = segments.len();
        for goto in gotos {
            segments[goto].suspend = Suspend::Goto(join);
        }
        match &mut segments[case].suspend {
            Suspend::Case {
                arms: slot,
                default_target: default_slot,
                ..
            } => {
                *slot = arms;
                *default_slot = default_target;
            }
            _ => unreachable!("flatten_case pushes a Case segment"),
        }
    }

    fn flatten_repeat(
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
            name: "__repeat_load".into(),
            args: vec![
                count.clone(),
                Expr::Lit(hdl_ir::Value::from_u64(64, idx as u64)),
            ],
            shapes: vec![],
        });
        self.flatten_push(segments, current, Suspend::None);
        let body_start = segments.len();
        self.flatten_into(body, segments, current, repeat_idx);
        self.flatten_push(
            segments,
            current,
            Suspend::RepeatBack {
                target: body_start,
                count_idx: idx,
            },
        );
    }
}
