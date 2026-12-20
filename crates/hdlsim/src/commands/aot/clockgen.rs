//! Clock-driven run loop emission: direct evaluation on each clock edge,
//! eliminating the event queue, edge detection, and process dispatch.
//!
//! Instead of:
//!   BTreeMap event lookup → drain active → edge detection → advance time
//! We generate:
//!   toggle clock → call posedge processes → apply NBA → toggle clock →
//!   call negedge processes → apply NBA → repeat

use super::clockdetect::ClockInfo;
use super::codegen::Codegen;
use std::fmt::Write as _;

impl Codegen<'_> {
    /// Emit a clock-driven run loop. Replaces the event-driven pump loop
    /// for designs where detect_clock() found a compatible clock.
    pub fn emit_clock_run_loop(&mut self, clock: &ClockInfo) {
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    fn run(&mut self) {{").expect("write to String is infallible");
        self.emit_clock_initial_settlement(clock);
        writeln!(self.out, "        loop {{").expect("write to String is infallible");
        self.emit_clock_posedge(clock);
        self.emit_clock_negedge(clock);
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_clock_initial_settlement(&mut self, clock: &ClockInfo) {
        writeln!(self.out, "        // Initial settlement at t=0")
            .expect("write to String is infallible");
        for pid in 0..self.flat.procs.len() {
            if pid == clock.clock_gen_proc {
                continue;
            }
            writeln!(self.out, "        self.proc{pid}_step();")
                .expect("write to String is infallible");
        }
        self.emit_clock_apply_nba();
        writeln!(self.out, "        if self.finished {{ return; }}")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_clock_posedge(&mut self, clock: &ClockInfo) {
        let clk = clock.clk_sig;
        let half_fs = clock.half_period_fs;
        let ty = self.ty;
        writeln!(self.out, "            // Posedge").expect("write to String is infallible");
        writeln!(self.out, "            self.time += {half_fs};")
            .expect("write to String is infallible");
        writeln!(self.out, "            self.sig[{clk}] = 1{ty};")
            .expect("write to String is infallible");
        for &pid in &clock.posedge_procs {
            writeln!(self.out, "            self.proc{pid}_step();")
                .expect("write to String is infallible");
        }
        for &pid in &clock.posedge_stimulus_procs {
            writeln!(self.out, "            self.proc{pid}_step();")
                .expect("write to String is infallible");
        }
        self.emit_clock_apply_nba();
        writeln!(self.out, "            if self.finished {{ break; }}")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_clock_negedge(&mut self, clock: &ClockInfo) {
        let clk = clock.clk_sig;
        let half_fs = clock.half_period_fs;
        let ty = self.ty;
        if !clock.negedge_procs.is_empty() || !clock.negedge_stimulus_procs.is_empty() {
            writeln!(self.out, "            // Negedge").expect("write to String is infallible");
            writeln!(self.out, "            self.time += {half_fs};")
                .expect("write to String is infallible");
            writeln!(self.out, "            self.sig[{clk}] = 0{ty};")
                .expect("write to String is infallible");
            for &pid in &clock.negedge_procs {
                writeln!(self.out, "            self.proc{pid}_step();")
                    .expect("write to String is infallible");
            }
            for &pid in &clock.negedge_stimulus_procs {
                writeln!(self.out, "            self.proc{pid}_step();")
                    .expect("write to String is infallible");
            }
            self.emit_clock_apply_nba();
            writeln!(self.out, "            if self.finished {{ break; }}")
                .expect("write to String is infallible");
            writeln!(self.out).expect("write to String is infallible");
        } else {
            writeln!(self.out, "            self.time += {half_fs};")
                .expect("write to String is infallible");
            writeln!(self.out, "            self.sig[{clk}] = 0{ty};")
                .expect("write to String is infallible");
        }
    }

    /// Apply NBA updates inline. Only for signals that have NBA assignments.
    fn emit_clock_apply_nba(&mut self) {
        let nba_sigs = self.collect_nba_signals();
        for sid in &nba_sigs {
            writeln!(
                self.out,
                "        if let Some(v) = self.sig_nba[{sid}].take() {{"
            )
            .expect("write to String is infallible");
            writeln!(self.out, "            self.sig[{sid}] = v;")
                .expect("write to String is infallible");
            writeln!(self.out, "        }}").expect("write to String is infallible");
        }
    }
}
