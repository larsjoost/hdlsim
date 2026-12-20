//! Process emission: stateless functions and stateful state machines.

use super::check::has_suspension;
use super::codegen::{Codegen, Segment, Suspend};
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
        writeln!(
            self.out,
            "                    self.events.entry(wake).or_default().push({pid});"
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
        // Event-driven mode: store edges for the edge detection loop.
        for (i, (sid, kind)) in edges.iter().enumerate() {
            let k = match kind {
                EdgeKind::Pos => 0u8,
                EdgeKind::Neg => 1u8,
                EdgeKind::Any => 2u8,
            };
            writeln!(
                self.out,
                "                    self.wait_edges[{pid}][{i}] = ({sid}, {k});"
            )
            .expect("write to String is infallible");
        }
        writeln!(
            self.out,
            "                    self.wait_edge_len[{pid}] = {};",
            edges.len()
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    self.pc[{pid}] = {next};")
            .expect("write to String is infallible");
        writeln!(self.out, "                    return;").expect("write to String is infallible");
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
            Stmt::Delay { time_fs, stmt } => {
                self.flatten_push(segments, current, Suspend::Delay(*time_fs));
                self.flatten_into(stmt, segments, current, repeat_idx);
            }
            Stmt::Wait { sens, body } => {
                let edges: Vec<(u32, EdgeKind)> = sens.iter().map(|e| (e.sig, e.kind)).collect();
                self.flatten_push(segments, current, Suspend::Wait(edges));
                self.flatten_into(body, segments, current, repeat_idx);
            }
            Stmt::Repeat { count, body } => {
                self.flatten_repeat(count, body, segments, current, repeat_idx);
            }
            other => current.push(other.clone()),
        }
    }

    fn flatten_push(&self, segments: &mut Vec<Segment>, current: &mut Vec<Stmt>, suspend: Suspend) {
        segments.push(Segment {
            stmts: std::mem::take(current),
            suspend,
        });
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
