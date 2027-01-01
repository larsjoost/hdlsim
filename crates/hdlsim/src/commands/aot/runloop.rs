//! Run loop emission: the event-driven simulation loop.

use super::codegen::Codegen;
use hdl_ir::{EdgeKind, ProcKind, Sens, Stmt};
use std::fmt::Write as _;

impl Codegen<'_> {
    pub fn emit_run_loop(&mut self) {
        let n_sig = self.flat.signals.len();
        let n_proc = self.flat.procs.len();
        let has_assigns = !self.assign_schedule.is_empty() || self.pca.has_dynamic();
        let start_list = initial_active_procs(self.flat)
            .iter()
            .map(|pid| pid.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        self.out.push_str("    fn run(&mut self) -> bool {\n");
        writeln!(
            self.out,
            "        let mut active: Vec<usize> = vec![{start_list}];"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let mut head: usize = 0;")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        if self.monitors.has_entries() && has_assigns {
            self.emit_run_assigns("        ");
        }
        writeln!(self.out, "        loop {{").expect("write to String is infallible");
        self.emit_run_drain(n_proc);
        writeln!(self.out, "            active.clear();").expect("write to String is infallible");
        writeln!(self.out, "            head = 0;").expect("write to String is infallible");
        writeln!(self.out, "            self.cur_gen += 1;")
            .expect("write to String is infallible");
        writeln!(self.out, "            if self.finished {{ break false; }}")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        self.emit_run_nba(n_sig);
        if has_assigns {
            self.emit_run_assigns("            ");
        }
        self.emit_run_edge_sens();
        self.emit_run_edge_wait(n_proc);
        self.emit_monitor_check();
        self.emit_run_update_prev(n_sig);
        writeln!(
            self.out,
            "            if !active.is_empty() {{ continue; }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        self.emit_run_advance();
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        self.emit_wait_cond_helper();
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_wait_cond_helper(&mut self) {
        if !self.has_wait_iff {
            return;
        }
        let conds = self.wait_conds.clone();
        writeln!(
            self.out,
            "    fn eval_wait_cond(&mut self, id: u32) -> bool {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        match id {{").expect("write to String is infallible");
        for (i, cond) in conds.iter().enumerate() {
            let code = self.gen_expr(cond);
            writeln!(self.out, "            {i} => ({code}) != 0,")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "            _ => true,").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }

    fn emit_run_drain(&mut self, n_proc: usize) {
        writeln!(self.out, "            while head < active.len() {{")
            .expect("write to String is infallible");
        writeln!(self.out, "                let pid = active[head];")
            .expect("write to String is infallible");
        writeln!(self.out, "                head += 1;").expect("write to String is infallible");
        writeln!(self.out, "                match pid {{").expect("write to String is infallible");
        for pid in 0..n_proc {
            writeln!(
                self.out,
                "                    {pid} => self.proc{pid}_step(),"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                    _ => {{}},")
            .expect("write to String is infallible");
        writeln!(self.out, "                }}").expect("write to String is infallible");
        writeln!(self.out, "            }}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_run_nba(&mut self, n_sig: usize) {
        let _ = n_sig;
        // Only emit NBA application code for signals that actually have
        // non-blocking assignments somewhere in the design.
        let nba_sigs = self.collect_nba_signals();
        for sid in &nba_sigs {
            if self.wide_index(*sid).is_some() {
                continue;
            }
            if self.force_sigs.contains(sid) {
                self.emit_forced_nba(*sid, "            ");
                continue;
            }
            if self.pca.has_target(*sid) {
                self.emit_pca_nba(*sid, "            ");
                continue;
            }
            writeln!(
                self.out,
                "            if let Some(v) = self.sig_nba[{sid}].take() {{"
            )
            .expect("write to String is infallible");
            self.emit_edge_capture_if(*sid, "v", "                ");
            writeln!(
                self.out,
                "                self.sig_prev[{sid}] = self.sig[{sid}];"
            )
            .expect("write to String is infallible");
            self.emit_sig_prev_x_snapshot(*sid, "                ");
            writeln!(self.out, "                self.sig[{sid}] = v;")
                .expect("write to String is infallible");
            if self.aot_4state() {
                writeln!(
                    self.out,
                    "                self.sig_x[{sid}] = self.sig_nba_x[{sid}].take().unwrap_or(0);"
                )
                .expect("write to String is infallible");
            }
            writeln!(self.out, "            }}").expect("write to String is infallible");
        }
        self.emit_wide_nba_commit();
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Collect signal IDs that have non-blocking assignments anywhere in
    /// the design (process bodies + continuous assigns).
    pub fn collect_nba_signals(&self) -> Vec<u32> {
        let mut sigs = std::collections::BTreeSet::new();
        for proc in &self.flat.procs {
            collect_nba_from_stmt(&proc.body, &mut sigs);
        }
        sigs.into_iter().collect()
    }

    fn emit_run_assigns(&mut self, pad: &str) {
        if self.pca.has_direct_volatile() {
            self.emit_direct_volatile_assigns(pad);
            return;
        }
        writeln!(self.out, "{pad}for _ in 0..100 {{").expect("write to String is infallible");
        writeln!(self.out, "{pad}    if !self.eval_assigns() {{ break; }}")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_run_edge_sens(&mut self) {
        for (pid, proc) in self.flat.procs.iter().enumerate() {
            let Sens::List(edges) = &proc.sens else {
                continue;
            };
            if edges.is_empty() {
                continue;
            }
            let conds = self.edge_conds(edges).join(" || ");
            let conds = if super::check::has_wait_until(&proc.body) {
                format!("self.wait_until_state[{pid}] == WaitState::Idle && ({conds})")
            } else {
                conds
            };
            writeln!(self.out, "            if {conds} {{").expect("write to String is infallible");
            writeln!(
                self.out,
                "                if self.pending_gen[{pid}] != self.cur_gen {{"
            )
            .expect("write to String is infallible");
            writeln!(
                self.out,
                "                    self.pending_gen[{pid}] = self.cur_gen;"
            )
            .expect("write to String is infallible");
            writeln!(self.out, "                    active.push({pid});")
                .expect("write to String is infallible");
            writeln!(self.out, "                }}").expect("write to String is infallible");
            writeln!(self.out, "            }}").expect("write to String is infallible");
        }
        writeln!(self.out).expect("write to String is infallible");
    }

    fn edge_conds(&self, edges: &[hdl_ir::Edge]) -> Vec<String> {
        edges
            .iter()
            .map(|e| {
                if let Some(code) = self.wide_edge_condition(e) {
                    return code;
                }
                let sid = e.sig;
                let known = self.edge_x_known(&format!("{sid}"));
                let base = match e.kind {
                    EdgeKind::Pos => {
                        format!("(self.sig_prev[{sid}] == 0 && self.sig[{sid}] == 1{known})")
                    }
                    EdgeKind::Neg => {
                        format!("(self.sig_prev[{sid}] == 1 && self.sig[{sid}] == 0{known})")
                    }
                    EdgeKind::Any => format!("(self.sig_prev[{sid}] != self.sig[{sid}])"),
                };
                if let Some(iff) = &e.iff {
                    let cond = self.gen_expr(iff);
                    format!("({base} && ({cond}) != 0)")
                } else {
                    base
                }
            })
            .collect()
    }

    fn emit_run_edge_wait(&mut self, n_proc: usize) {
        let _ = n_proc;
        // Generate specialized wait-edge checks only for processes that
        // actually contain Wait statements. Processes without waits never
        // set wait_edges, so checking them is pure overhead.
        for (pid, proc) in self.flat.procs.iter().enumerate() {
            if !super::check::has_suspension(&proc.body) {
                continue;
            }
            self.emit_wait_check_for_process(pid);
        }
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Emit a specialized wait-edge check for one process. Uses the
    /// fixed-size wait_edges array (no Vec, no heap allocation, no
    /// iterator overhead).
    fn emit_wait_check_for_process(&mut self, pid: usize) {
        writeln!(self.out, "            // Wait edges: process {pid}")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            if self.pending_gen[{pid}] != self.cur_gen && self.wait_edge_len[{pid}] > 0 {{"
        )
        .expect("write to String is infallible");
        self.emit_wait_edge_loop(pid);
        writeln!(self.out, "            }}").expect("write to String is infallible");
    }

    /// Emit the inner edge-checking loop for a process's wait edges.
    fn emit_wait_edge_loop(&mut self, pid: usize) {
        writeln!(
            self.out,
            "                for ei in 0..self.wait_edge_len[{pid}] as usize {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    let (sid, kind) = self.wait_edges[{pid}][ei];"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    let sid = sid as usize;")
            .expect("write to String is infallible");
        self.emit_edge_kind_match();
        if self.has_wait_iff {
            writeln!(
                self.out,
                "                    let cond = self.wait_edge_conds[{pid}][ei];"
            )
            .expect("write to String is infallible");
            writeln!(
                self.out,
                "                    let hit = hit && self.eval_wait_cond(cond);"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                    if hit {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "                        self.wait_edge_len[{pid}] = 0;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                        self.pending_gen[{pid}] = self.cur_gen;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                        active.push({pid});")
            .expect("write to String is infallible");
        writeln!(self.out, "                        break;")
            .expect("write to String is infallible");
        writeln!(self.out, "                    }}").expect("write to String is infallible");
        writeln!(self.out, "                }}").expect("write to String is infallible");
    }

    /// Emit the match on edge kind (Pos/Neg/Any) for wait edge checks.
    fn emit_edge_kind_match(&mut self) {
        writeln!(self.out, "                    let hit = match kind {{")
            .expect("write to String is infallible");
        let known = self.edge_x_known("sid");
        writeln!(
            self.out,
            "                        0 => self.sig_prev[sid] == 0 && self.sig[sid] == 1{known},"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                        1 => self.sig_prev[sid] == 1 && self.sig[sid] == 0{known},"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                        _ => self.sig_prev[sid] != self.sig[sid],"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    }};").expect("write to String is infallible");
    }

    fn emit_run_update_prev(&mut self, n_sig: usize) {
        let _ = n_sig;
        // Only update sig_prev for signals actually used in edge detection
        // (sensitivity lists + wait statements). Other signals never have
        // their prev value read, so updating them is pure overhead.
        let edge_sigs = self.collect_edge_signals();
        if edge_sigs.is_empty() {
            return;
        }
        for sid in &edge_sigs {
            if self.emit_wide_prev_update(*sid, "            ") {
                continue;
            }
            writeln!(
                self.out,
                "            self.sig_prev[{sid}] = self.sig[{sid}];"
            )
            .expect("write to String is infallible");
            self.emit_sig_prev_x_snapshot(*sid, "            ");
        }
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Collect all signal IDs used in edge detection: process sensitivity
    /// lists and Wait statement edges.
    fn collect_edge_signals(&self) -> Vec<u32> {
        let mut sigs = std::collections::BTreeSet::new();
        for proc in &self.flat.procs {
            if let Sens::List(edges) = &proc.sens {
                for e in edges {
                    sigs.insert(e.sig);
                }
            }
            collect_wait_signals(&proc.body, &mut sigs);
        }
        sigs.into_iter().collect()
    }

    fn emit_run_advance(&mut self) {
        writeln!(
            self.out,
            "            let next = self.events.keys().next().copied();"
        )
        .expect("write to String is infallible");
        let max_time_fs = self.max_time_fs;
        writeln!(self.out, "            match next {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "                Some(t) if t <= {max_time_fs} => {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    self.time = t;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    if let Some(events) = self.events.remove(&t) {{"
        )
        .expect("write to String is infallible");
        if self.has_wait_until || self.has_delayed {
            self.emit_run_events();
        } else {
            writeln!(self.out, "                        active.extend(events);")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "                    }}").expect("write to String is infallible");
        writeln!(self.out, "                }}").expect("write to String is infallible");
        writeln!(self.out, "                Some(_) => break true,")
            .expect("write to String is infallible");
        writeln!(self.out, "                None => break false,")
            .expect("write to String is infallible");
        writeln!(self.out, "            }}").expect("write to String is infallible");
    }

    fn emit_run_events(&mut self) {
        writeln!(self.out, "                        for event in events {{")
            .expect("write to String is infallible");
        writeln!(self.out, "                            match event {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                Event::Resume(pid) => active.push(pid),"
        )
        .expect("write to String is infallible");
        if self.has_wait_until {
            self.emit_wait_timeout_event();
        }
        if self.has_delayed {
            self.emit_delayed_event();
        }
        writeln!(self.out, "                            }}")
            .expect("write to String is infallible");
        writeln!(self.out, "                        }}").expect("write to String is infallible");
    }

    fn emit_wait_timeout_event(&mut self) {
        writeln!(
            self.out,
            "                                Event::WaitTimeout {{ pid, gen }} => {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                    if self.wait_until_state[pid] == WaitState::Parked && self.wait_timeout_gen[pid] == gen {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                        self.wait_until_state[pid] = WaitState::Timeout;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                        self.wait_edge_len[pid] = 0;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                        active.push(pid);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                                    }}")
            .expect("write to String is infallible");
        writeln!(self.out, "                                }}")
            .expect("write to String is infallible");
    }

    pub fn emit_main(&mut self) {
        writeln!(self.out, "fn main() {{").expect("write to String is infallible");
        writeln!(self.out, "    let mut sim = Sim::new();").expect("write to String is infallible");
        writeln!(self.out, "    if sim.run() && sim.exit_code == 0 {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        println!(\"hdlsim: INCOMPLETE — max-time reached at {{}}fs\", sim.time);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "    std::process::exit(sim.exit_code);")
            .expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
    }
}

/// Processes that run once at t=0, mirroring the interpreter's start rule
/// (sim/pump.rs ensure_started): Initial procs, always @*, bare always
/// blocks, and VHDL processes (initial flag) run at t=0; Verilog
/// edge-triggered always blocks wait for their first edge.
fn initial_active_procs(flat: &hdl_ir::elab::Flat) -> Vec<usize> {
    flat.procs
        .iter()
        .enumerate()
        .filter_map(|(pid, p)| {
            let start = match (&p.kind, &p.sens) {
                (ProcKind::Initial, _) => true,
                (ProcKind::Always, Sens::All) => true,
                (ProcKind::Always, Sens::List(es)) => es.is_empty() || p.initial,
            };
            start.then_some(pid)
        })
        .collect()
}

/// Collect signal IDs from all Wait statement edge lists in a statement tree.
fn collect_wait_signals(s: &Stmt, sigs: &mut std::collections::BTreeSet<u32>) {
    match s {
        Stmt::Spanned { inner, .. } => collect_wait_signals(inner, sigs),
        Stmt::Block(ss) => {
            for s in ss {
                collect_wait_signals(s, sigs);
            }
        }
        Stmt::If { then, els, .. } => {
            collect_wait_signals(then, sigs);
            if let Some(e) = els {
                collect_wait_signals(e, sigs);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                collect_wait_signals(body, sigs);
            }
            if let Some(d) = default {
                collect_wait_signals(d, sigs);
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            collect_wait_signals(init, sigs);
            collect_wait_signals(step, sigs);
            collect_wait_signals(body, sigs);
        }
        Stmt::Wait { sens, body } => {
            for e in sens {
                sigs.insert(e.sig);
            }
            collect_wait_signals(body, sigs);
        }
        Stmt::WaitUntil { sens, .. } => {
            for e in sens {
                sigs.insert(e.sig);
            }
        }
        Stmt::Delay { stmt, .. } => collect_wait_signals(stmt, sigs),
        Stmt::Repeat { body, .. } => collect_wait_signals(body, sigs),
        _ => {}
    }
}

/// Collect the base signal IDs from an LHS expression (handles
/// Sig, Sel, Idx, and Concat).
fn collect_lhs_base_signals(e: &hdl_ir::Expr, sigs: &mut std::collections::BTreeSet<u32>) {
    match e {
        hdl_ir::Expr::Sig(sid) => {
            sigs.insert(*sid);
        }
        hdl_ir::Expr::Sel { e, .. } | hdl_ir::Expr::Idx { e, .. } => {
            collect_lhs_base_signals(e, sigs);
        }
        hdl_ir::Expr::Concat(parts) => {
            for p in parts {
                collect_lhs_base_signals(p, sigs);
            }
        }
        _ => {}
    }
}

/// Collect signal IDs that are targets of non-blocking assignments.
fn collect_nba_from_stmt(s: &Stmt, sigs: &mut std::collections::BTreeSet<u32>) {
    match s {
        Stmt::Spanned { inner, .. } => collect_nba_from_stmt(inner, sigs),
        Stmt::Block(ss) => {
            for s in ss {
                collect_nba_from_stmt(s, sigs);
            }
        }
        Stmt::If { then, els, .. } => {
            collect_nba_from_stmt(then, sigs);
            if let Some(e) = els {
                collect_nba_from_stmt(e, sigs);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                collect_nba_from_stmt(body, sigs);
            }
            if let Some(d) = default {
                collect_nba_from_stmt(d, sigs);
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            collect_nba_from_stmt(init, sigs);
            collect_nba_from_stmt(step, sigs);
            collect_nba_from_stmt(body, sigs);
        }
        Stmt::Assign { lhs, nba: true, .. } => {
            collect_lhs_base_signals(lhs, sigs);
        }
        Stmt::AssignDelayed { lhs, .. } => {
            collect_lhs_base_signals(lhs, sigs);
        }
        Stmt::Delay { stmt, .. } => collect_nba_from_stmt(stmt, sigs),
        Stmt::Wait { body, .. } => collect_nba_from_stmt(body, sigs),
        Stmt::Repeat { body, .. } => collect_nba_from_stmt(body, sigs),
        _ => {}
    }
}
