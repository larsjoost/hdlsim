//! Run loop emission: the event-driven simulation loop.

use super::codegen::Codegen;
use hdl_ir::{EdgeKind, Sens};
use std::fmt::Write as _;

impl Codegen<'_> {
    pub fn emit_run_loop(&mut self) {
        let n_sig = self.flat.signals.len();
        let n_proc = self.flat.procs.len();
        let has_assigns = !self.assign_schedule.is_empty();
        writeln!(self.out, "impl Sim {{").unwrap();
        writeln!(self.out, "    fn run(&mut self) {{").unwrap();
        writeln!(
            self.out,
            "        let mut active: Vec<usize> = (0..{n_proc}).collect();"
        )
        .unwrap();
        writeln!(self.out, "        let mut head: usize = 0;").unwrap();
        writeln!(self.out).unwrap();
        writeln!(self.out, "        loop {{").unwrap();
        self.emit_run_drain(n_proc);
        writeln!(self.out, "            active.clear();").unwrap();
        writeln!(self.out, "            head = 0;").unwrap();
        writeln!(self.out, "            if self.finished {{ break; }}").unwrap();
        writeln!(self.out).unwrap();
        self.emit_run_nba(n_sig);
        if has_assigns {
            self.emit_run_assigns(n_sig);
        }
        self.emit_run_edge_sens();
        self.emit_run_edge_wait(n_proc);
        self.emit_run_update_prev(n_sig);
        writeln!(
            self.out,
            "            if !active.is_empty() {{ continue; }}"
        )
        .unwrap();
        writeln!(self.out).unwrap();
        self.emit_run_advance();
        writeln!(self.out, "        }}").unwrap();
        writeln!(self.out, "    }}").unwrap();
        writeln!(self.out, "}}").unwrap();
        writeln!(self.out).unwrap();
    }

    fn emit_run_drain(&mut self, n_proc: usize) {
        writeln!(self.out, "            while head < active.len() {{").unwrap();
        writeln!(self.out, "                let pid = active[head];").unwrap();
        writeln!(self.out, "                head += 1;").unwrap();
        writeln!(self.out, "                match pid {{").unwrap();
        for pid in 0..n_proc {
            writeln!(
                self.out,
                "                    {pid} => self.proc{pid}_step(),"
            )
            .unwrap();
        }
        writeln!(self.out, "                    _ => {{}},").unwrap();
        writeln!(self.out, "                }}").unwrap();
        writeln!(self.out, "            }}").unwrap();
        writeln!(self.out).unwrap();
    }

    fn emit_run_nba(&mut self, n_sig: usize) {
        writeln!(self.out, "            for i in 0..{n_sig} {{").unwrap();
        writeln!(
            self.out,
            "                if let Some(v) = self.sig_nba[i].take() {{"
        )
        .unwrap();
        writeln!(
            self.out,
            "                    self.sig_prev[i] = self.sig[i];"
        )
        .unwrap();
        writeln!(self.out, "                    self.sig[i] = v;").unwrap();
        writeln!(self.out, "                }}").unwrap();
        writeln!(self.out, "            }}").unwrap();
        writeln!(self.out).unwrap();
    }

    fn emit_run_assigns(&mut self, n_sig: usize) {
        writeln!(self.out, "            for _ in 0..100 {{").unwrap();
        writeln!(
            self.out,
            "                if !self.eval_assigns() {{ break; }}"
        )
        .unwrap();
        writeln!(self.out, "                for i in 0..{n_sig} {{").unwrap();
        writeln!(
            self.out,
            "                    self.sig_prev[i] = self.sig[i];"
        )
        .unwrap();
        writeln!(self.out, "                }}").unwrap();
        writeln!(self.out, "            }}").unwrap();
        writeln!(self.out).unwrap();
    }

    fn emit_run_edge_sens(&mut self) {
        for (pid, proc) in self.flat.procs.iter().enumerate() {
            let Sens::List(edges) = &proc.sens else {
                continue;
            };
            if edges.is_empty() {
                continue;
            }
            let conds = self.edge_conds(edges);
            writeln!(self.out, "            if {} {{", conds.join(" || ")).unwrap();
            writeln!(self.out, "                if !active.contains(&{pid}) {{").unwrap();
            writeln!(self.out, "                    active.push({pid});").unwrap();
            writeln!(self.out, "                }}").unwrap();
            writeln!(self.out, "            }}").unwrap();
        }
        writeln!(self.out).unwrap();
    }

    fn edge_conds(&self, edges: &[hdl_ir::Edge]) -> Vec<String> {
        edges
            .iter()
            .map(|e| {
                let sid = e.sig;
                match e.kind {
                    EdgeKind::Pos => {
                        format!("(self.sig_prev[{sid}] == 0 && self.sig[{sid}] == 1)")
                    }
                    EdgeKind::Neg => {
                        format!("(self.sig_prev[{sid}] == 1 && self.sig[{sid}] == 0)")
                    }
                    EdgeKind::Any => format!("(self.sig_prev[{sid}] != self.sig[{sid}])"),
                }
            })
            .collect()
    }

    fn emit_run_edge_wait(&mut self, n_proc: usize) {
        writeln!(self.out, "            for pid in 0..{n_proc} {{").unwrap();
        writeln!(
            self.out,
            "                if active.contains(&pid) || self.wait_edges[pid].is_empty() {{ continue; }}"
        )
        .unwrap();
        writeln!(
            self.out,
            "                let triggered = self.wait_edges[pid].iter().any(|&(sid, kind)| {{"
        )
        .unwrap();
        writeln!(self.out, "                    let sid = sid as usize;").unwrap();
        writeln!(self.out, "                    match kind {{").unwrap();
        writeln!(
            self.out,
            "                        0 => self.sig_prev[sid] == 0 && self.sig[sid] == 1,"
        )
        .unwrap();
        writeln!(
            self.out,
            "                        1 => self.sig_prev[sid] == 1 && self.sig[sid] == 0,"
        )
        .unwrap();
        writeln!(
            self.out,
            "                        _ => self.sig_prev[sid] != self.sig[sid],"
        )
        .unwrap();
        writeln!(self.out, "                    }}").unwrap();
        writeln!(self.out, "                }});").unwrap();
        writeln!(self.out, "                if triggered {{").unwrap();
        writeln!(
            self.out,
            "                    self.wait_edges[pid].clear();"
        )
        .unwrap();
        writeln!(self.out, "                    active.push(pid);").unwrap();
        writeln!(self.out, "                }}").unwrap();
        writeln!(self.out, "            }}").unwrap();
        writeln!(self.out).unwrap();
    }

    fn emit_run_update_prev(&mut self, n_sig: usize) {
        writeln!(self.out, "            for i in 0..{n_sig} {{").unwrap();
        writeln!(self.out, "                self.sig_prev[i] = self.sig[i];").unwrap();
        writeln!(self.out, "            }}").unwrap();
        writeln!(self.out).unwrap();
    }

    fn emit_run_advance(&mut self) {
        writeln!(
            self.out,
            "            let next = self.events.keys().next().copied();"
        )
        .unwrap();
        writeln!(self.out, "            match next {{").unwrap();
        writeln!(self.out, "                Some(t) => {{").unwrap();
        writeln!(self.out, "                    self.time = t;").unwrap();
        writeln!(
            self.out,
            "                    if let Some(pids) = self.events.remove(&t) {{"
        )
        .unwrap();
        writeln!(self.out, "                        active.extend(pids);").unwrap();
        writeln!(self.out, "                    }}").unwrap();
        writeln!(self.out, "                }}").unwrap();
        writeln!(self.out, "                None => break,").unwrap();
        writeln!(self.out, "            }}").unwrap();
    }

    pub fn emit_main(&mut self) {
        writeln!(self.out, "fn main() {{").unwrap();
        writeln!(self.out, "    let mut sim = Sim::new();").unwrap();
        writeln!(self.out, "    sim.run();").unwrap();
        writeln!(self.out, "    std::process::exit(sim.exit_code);").unwrap();
        writeln!(self.out, "}}").unwrap();
    }
}
