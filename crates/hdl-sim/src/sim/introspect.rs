//! The introspection (debug) API: find signals, read values and memories,
//! and dump the elaborated design — what `hdlsim debug` and external tools
//! use to inspect a running (or finished) kernel without changing it.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use hdl_ir::elab::{Flat, FlatSigId};
use hdl_ir::value::Value;
use hdl_ir::Sens;
use std::fmt::Write;

impl Simulator {
    /// Number of test failures so far (severity failure assert/report,
    /// `$fatal`, SVA assertions). CLI runners exit non-zero when this is
    /// > 0 after `run`; severity error reports do not count.
    pub fn failures(&self) -> u64 {
        self.failures
    }

    /// Number of assertions evaluated so far (VHDL assert, Verilog assert,
    /// SVA assertions). The CLI's PASSED verdict line reports this so a
    /// green run is greppable rather than inferred from silence.
    pub fn assertions_evaluated(&self) -> u64 {
        self.assertions_evaluated
    }

    /// True when scheduled events remain beyond the current time (the time
    /// wheel is non-empty) or work is pending in the active/NBA queues.
    /// A run stopped by `--max-time` with pending events did not finish —
    /// the CLI reports INCOMPLETE rather than a silent green.
    pub fn has_pending_events(&self) -> bool {
        !self.time_events.is_empty() || !self.active.is_empty() || !self.nba.is_empty()
    }

    /// True when the run was stopped by an internal error guard
    /// (combinational loop, delta-cycle/process-step limit): exit nonzero.
    pub fn error_stopped(&self) -> bool {
        self.error_stopped
    }

    /// STATUS argument passed to VHDL `std.env.finish(status)` (VHDL-2008),
    /// or `None` when the simulation ended by bare `finish`, `$finish`, or
    /// running out of events. CLI runners may use it as the process exit code.
    pub fn finish_status(&self) -> Option<i32> {
        self.finish_status
    }

    /// Find a signal by id (`"#57"`), full hierarchical name (`tb.dut.q`), or
    /// leaf name (`q`). Leaf match returns the first hit.
    pub fn signal_id(&self, name: &str) -> Option<FlatSigId> {
        if let Some(num) = name.strip_prefix('#') {
            return num
                .parse::<FlatSigId>()
                .ok()
                .filter(|i| (*i as usize) < self.flat.signals.len());
        }
        if let Some(i) = self.flat.signals.iter().position(|s| s.name == name) {
            return Some(i as FlatSigId);
        }
        self.flat
            .signals
            .iter()
            .position(|s| s.name.rsplit('.').next() == Some(name))
            .map(|i| i as FlatSigId)
    }

    /// Last driver of `sig` as `(time_fs, driver label)` — a process origin
    /// like `always @(posedge clk)`, or `"continuous assign"` for `assign`.
    /// `None` when the signal never changed value.
    pub fn driver_of(&self, sig: FlatSigId) -> Option<(u64, &str)> {
        let (p, t) = self.last_driver.get(sig as usize).copied().flatten()?;
        let name = if p == u32::MAX {
            "continuous assign"
        } else {
            self.flat
                .procs
                .get(p as usize)
                .map(|pr| pr.origin.as_str())
                .unwrap_or("<unknown process>")
        };
        Some((t, name))
    }

    pub fn signal_name(&self, id: FlatSigId) -> &str {
        &self.flat.signals[id as usize].name
    }

    pub fn signal_width(&self, id: FlatSigId) -> usize {
        self.flat.signals[id as usize].width
    }

    pub fn signal_value(&self, id: FlatSigId) -> Value {
        // Memory-backed signals report the concatenated words, not the
        // (possibly stale) flat slot — element writes never touch `vals`.
        if self.is_mem[id as usize] {
            return self.mem_flat(id as usize);
        }
        self.vals[id as usize].clone()
    }

    pub fn signal_is_mem(&self, id: FlatSigId) -> bool {
        self.is_mem[id as usize]
    }

    /// Number of words in a memory signal (0 for plain signals).
    pub fn mem_len(&self, id: FlatSigId) -> usize {
        if self.is_mem[id as usize] {
            self.mems[id as usize].len()
        } else {
            0
        }
    }

    pub fn mem_word(&self, id: FlatSigId, idx: usize) -> Option<Value> {
        self.mems[id as usize].get(idx).cloned()
    }

    pub fn proc_count(&self) -> usize {
        self.flat.procs.len()
    }

    pub fn proc_origin(&self, id: u32) -> &str {
        &self.flat.procs[id as usize].origin
    }

    /// Human-readable listing of the elaborated design: signals (with memory
    /// depth and init value), processes (with origin and sensitivity), and
    /// continuous assigns. Useful as a first step when debugging a design.
    pub fn dump_design(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "design: {} signals, {} processes, {} assigns, {} functions",
            self.flat.signals.len(),
            self.flat.procs.len(),
            self.flat.assigns.len(),
            self.flat.functions.len()
        );
        dump_signals(&self.flat, &mut out);
        dump_procs(&self.flat, &mut out);
        dump_funcs(&self.flat, &mut out);
        out
    }
}

/// One line per signal: hierarchical name, width, memory depth, signedness,
/// and the elaborated init value if any.
fn dump_signals(flat: &Flat, out: &mut String) {
    for (i, s) in flat.signals.iter().enumerate() {
        let mem = match s.mem {
            Some(d) => format!(" mem[0..{}]", d),
            None => String::new(),
        };
        let init = s
            .init
            .as_ref()
            .map(|v| format!(" init={}", crate::debug::fmt_value(v)))
            .unwrap_or_default();
        let sgn = if s.signed { " signed" } else { "" };
        let _ = writeln!(
            out,
            "  sig #{:<3} {:<40} w={:<3}{}{}{}",
            i, s.name, s.width, mem, sgn, init
        );
    }
}

/// One line per process: kind, sensitivity list (or `all`), and origin.
fn dump_procs(flat: &Flat, out: &mut String) {
    for (i, p) in flat.procs.iter().enumerate() {
        let sens = match &p.sens {
            Sens::List(es) => es
                .iter()
                .map(|e| format!("{:?}#{}", e.kind, e.sig))
                .collect::<Vec<_>>()
                .join(", "),
            Sens::All => "all".to_string(),
        };
        let _ = writeln!(
            out,
            "  proc #{:<3} {:?} sens=[{}] ({})",
            i, p.kind, sens, p.origin
        );
    }
}

/// One line per function/procedure in slot space: slot 0 is the return
/// value; the Debug rendering of the body makes lowered calls, slot reads
/// and index expressions visible without a rebuild.
fn dump_funcs(flat: &Flat, out: &mut String) {
    for (i, f) in flat.functions.iter().enumerate() {
        let slots = f
            .slots
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{}:w{}", if i == 0 { "ret" } else { "arg" }, w))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "  func #{:<3} {:<30} arity={} slots=[{}] body={:#?}",
            i, f.name, f.arity, slots, f.body
        );
    }
}
