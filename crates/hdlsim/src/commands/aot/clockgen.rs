//! Clock-driven run loop emission: direct evaluation on each clock edge,
//! eliminating the event queue, edge detection, and process dispatch.
//!
//! Instead of:
//!   BTreeMap event lookup → drain active → edge detection → advance time
//! We generate:
//!   toggle all clocks → call edge-triggered processes → apply NBA → repeat

use super::clockdetect::ClockInfo;
use super::codegen::Codegen;
use std::fmt::Write as _;

impl Codegen<'_> {
    /// Emit a clock-driven run loop. Replaces the event-driven pump loop
    /// for designs where detect_clock() found compatible clocks.
    pub fn emit_clock_run_loop(&mut self, clock: &ClockInfo) {
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    fn run(&mut self) -> bool {{")
            .expect("write to String is infallible");
        self.emit_clock_initial_settlement(clock);
        writeln!(self.out, "        loop {{").expect("write to String is infallible");
        self.emit_clock_edge(clock, true);
        self.emit_clock_edge(clock, false);
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_clock_initial_settlement(&mut self, clock: &ClockInfo) {
        writeln!(self.out, "        // Initial settlement at t=0")
            .expect("write to String is infallible");
        // Only call stimulus processes (initial blocks with clock waits).
        // Edge-triggered processes (always @(posedge/negedge clk)) must NOT
        // execute at t=0 — they only run on their respective clock edges.
        // Calling them here would cause an extra execution before the first edge.
        for c in &clock.clocks {
            for &pid in c
                .posedge_stimulus_procs
                .iter()
                .chain(c.negedge_stimulus_procs.iter())
            {
                writeln!(self.out, "        self.proc{pid}_step();")
                    .expect("write to String is infallible");
            }
        }
        // Delay-parked stimulus procs run once at t=0 (until their first
        // Delay suspends them into the event queue).
        for &pid in &clock.delay_procs {
            writeln!(self.out, "        self.proc{pid}_step();")
                .expect("write to String is infallible");
        }
        self.emit_clock_apply_nba();
        self.emit_clock_settle_assigns("        ");
        writeln!(self.out, "        if self.finished {{ return false; }}")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Emit one clock edge (posedge or negedge) for all clock domains.
    fn emit_clock_edge(&mut self, clock: &ClockInfo, posedge: bool) {
        let half_fs = clock.half_period_fs;
        let ty = self.ty;
        let edge_name = if posedge { "Posedge" } else { "Negedge" };
        let clk_val = if posedge { 1 } else { 0 };

        if !Self::edge_has_procs(clock, posedge) {
            self.emit_clock_toggle_only(clock, half_fs, clk_val, ty);
            return;
        }

        writeln!(self.out, "            // {edge_name}").expect("write to String is infallible");
        writeln!(self.out, "            self.time += {half_fs};")
            .expect("write to String is infallible");
        self.emit_clock_horizon(half_fs);
        self.emit_clock_drain_events(clock);
        self.emit_clock_toggles(clock, clk_val, ty);
        self.emit_edge_process_calls(clock, posedge);
        self.emit_clock_settle_assigns("            ");
        self.emit_clock_apply_nba();
        self.emit_clock_settle_assigns("            ");
        writeln!(self.out, "            if self.finished {{ break false; }}")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Settle continuous assigns to a fixpoint (bounded at 100 passes).
    /// Emitted only when the design has continuous assigns. Clock-driven
    /// mode must settle after every mutation point — otherwise
    /// assign-driven signals read stale (silent wrong results, e.g. an
    /// edge proc capturing an assign output).
    fn emit_clock_settle_assigns(&mut self, pad: &str) {
        if self.assign_schedule.is_empty() {
            return;
        }
        writeln!(self.out, "{pad}for _ in 0..100 {{").expect("write to String is infallible");
        writeln!(self.out, "{pad}    if !self.eval_assigns() {{ break; }}")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    /// Fire due events (delay-parked stimulus wake-ups) after the time
    /// advance, before the clock toggles — matching the interpreter, where
    /// a timeout resumption at T observes the pre-edge state. Emitted only
    /// when the design has delay-parked stimulus procs; their delays are
    /// guaranteed multiples of the half period, so wake-ups land exactly
    /// on edge times.
    fn emit_clock_drain_events(&mut self, clock: &ClockInfo) {
        if clock.delay_procs.is_empty() {
            return;
        }
        let n_proc = self.flat.procs.len();
        writeln!(
            self.out,
            "            while let Some(&t) = self.events.keys().next() {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                if t > self.time {{ break; }}")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "                let pids = self.events.remove(&t).unwrap();"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                for pid in pids {{")
            .expect("write to String is infallible");
        writeln!(self.out, "                    match pid {{")
            .expect("write to String is infallible");
        for pid in 0..n_proc {
            writeln!(
                self.out,
                "                        {pid} => self.proc{pid}_step(),"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                        _ => {{}},")
            .expect("write to String is infallible");
        writeln!(self.out, "                    }}").expect("write to String is infallible");
        writeln!(self.out, "                }}").expect("write to String is infallible");
        writeln!(self.out, "            }}").expect("write to String is infallible");
        writeln!(self.out, "            if self.finished {{ break false; }}")
            .expect("write to String is infallible");
    }

    fn edge_has_procs(clock: &ClockInfo, posedge: bool) -> bool {
        // Delay-parked stimulus forces the full edge sequence on every
        // edge so due events are drained (a toggle-only edge would fire
        // them one edge late).
        if !clock.delay_procs.is_empty() {
            return true;
        }
        clock.clocks.iter().any(|c| {
            if posedge {
                !c.posedge_procs.is_empty() || !c.posedge_stimulus_procs.is_empty()
            } else {
                !c.negedge_procs.is_empty() || !c.negedge_stimulus_procs.is_empty()
            }
        })
    }

    fn emit_clock_toggle_only(&mut self, clock: &ClockInfo, half_fs: u64, clk_val: i32, ty: &str) {
        writeln!(self.out, "            self.time += {half_fs};")
            .expect("write to String is infallible");
        self.emit_clock_horizon(half_fs);
        self.emit_clock_toggles(clock, clk_val, ty);
    }

    fn emit_clock_horizon(&mut self, half_fs: u64) {
        let max_time_fs = self.max_time_fs;
        writeln!(self.out, "            if self.time > {max_time_fs} {{")
            .expect("write to String is infallible");
        writeln!(self.out, "                self.time -= {half_fs};")
            .expect("write to String is infallible");
        writeln!(self.out, "                break true;").expect("write to String is infallible");
        writeln!(self.out, "            }}").expect("write to String is infallible");
    }

    fn emit_clock_toggles(&mut self, clock: &ClockInfo, clk_val: i32, ty: &str) {
        for c in &clock.clocks {
            writeln!(
                self.out,
                "            self.sig[{}] = {clk_val}{ty};",
                c.clk_sig
            )
            .expect("write to String is infallible");
            if self.aot_4state() {
                writeln!(self.out, "            self.sig_x[{}] = 0;", c.clk_sig)
                    .expect("write to String is infallible");
            }
        }
    }

    /// Call all edge-triggered processes first, then all stimulus.
    /// This ensures stimulus assignments (e.g. rst=0) don't affect
    /// edge-triggered processes on the same edge.
    fn emit_edge_process_calls(&mut self, clock: &ClockInfo, posedge: bool) {
        for c in &clock.clocks {
            let procs = if posedge {
                &c.posedge_procs
            } else {
                &c.negedge_procs
            };
            for &pid in procs {
                writeln!(self.out, "            self.proc{pid}_step();")
                    .expect("write to String is infallible");
            }
        }
        for c in &clock.clocks {
            let stim = if posedge {
                &c.posedge_stimulus_procs
            } else {
                &c.negedge_stimulus_procs
            };
            for &pid in stim {
                writeln!(self.out, "            self.proc{pid}_step();")
                    .expect("write to String is infallible");
            }
        }
    }

    /// Apply NBA updates inline. Only for signals that have NBA assignments.
    fn emit_clock_apply_nba(&mut self) {
        let nba_sigs = self.collect_nba_signals();
        for sid in &nba_sigs {
            if self.force_sigs.contains(sid) {
                self.emit_forced_nba(*sid, "        ");
                continue;
            }
            if self.pca.has_target(*sid) {
                self.emit_pca_nba(*sid, "        ");
                continue;
            }
            writeln!(
                self.out,
                "        if let Some(v) = self.sig_nba[{sid}].take() {{"
            )
            .expect("write to String is infallible");
            if self.aot_4state() {
                writeln!(
                    self.out,
                    "            let _ = self.sig_nba_x[{sid}].take();"
                )
                .expect("write to String is infallible");
            }
            writeln!(self.out, "            self.sig[{sid}] = v;")
                .expect("write to String is infallible");
            if self.aot_4state() {
                writeln!(self.out, "            self.sig_x[{sid}] = 0;")
                    .expect("write to String is infallible");
            }
            writeln!(self.out, "        }}").expect("write to String is infallible");
        }
    }
}
