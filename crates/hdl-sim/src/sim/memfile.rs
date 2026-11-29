//! The memory load/store tasks: `$readmemh`/`$readmemb`/`$writememh`/
//! `$writememb` (LRM 21.4) — address-directive-aware file parsing with the
//! actionable warnings for out-of-range addresses.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::value::Value;
use hdl_ir::{Expr, SigId};

impl Simulator {
    /// Optional START/FINISH address arguments of the memory load/store
    /// tasks (LRM 21.4), evaluated once in the caller's frame.
    pub(super) fn mem_task_range(
        &mut self,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> (Option<u64>, Option<u64>) {
        let start = args
            .get(2)
            .map(|a| self.eval_expr(a, locals))
            .and_then(|v| v.to_u64());
        let finish = args
            .get(3)
            .map(|a| self.eval_expr(a, locals))
            .and_then(|v| v.to_u64());
        (start, finish)
    }

    /// $readmemh/$readmemb (LRM 21.4): load data words into the memory,
    /// overwriting in place from address 0 or the last `@hex` address
    /// directive. Words outside the optional [start, finish] window are
    /// skipped; an address beyond the declared depth grows the memory with
    /// a warning, since reads index the same storage.
    pub(super) fn read_mem_file(
        &mut self,
        mem: &SigId,
        fname: &str,
        binary: bool,
        range: (Option<u64>, Option<u64>),
    ) {
        let Ok(text) = std::fs::read_to_string(fname) else {
            self.mem_task_msg(
                format!("cannot read memory file '{fname}'"),
                MessageSeverity::Error,
            );
            return;
        };
        let sig = *mem as usize;
        let width = self.flat.signals[sig].width.max(1);
        let depth = self.mems[sig].len();
        // Loading begins at the START argument; `@` directives in the file
        // override from there (LRM 21.4).
        let mut addr: u64 = range.0.unwrap_or(0);
        let mut warned = false;
        for tok in text.split_whitespace() {
            if let Some(hex) = tok.strip_prefix('@') {
                match u64::from_str_radix(&hex.replace('_', ""), 16) {
                    Ok(a) => addr = a,
                    Err(_) => self.mem_task_msg(
                        format!("bad address directive '{tok}' in '{fname}'"),
                        MessageSeverity::Warning,
                    ),
                }
                continue;
            }
            let in_window = range.0.is_none_or(|s| addr >= s) && range.1.is_none_or(|f| addr <= f);
            let lit = if binary {
                format!("'b{}", tok.replace('_', ""))
            } else {
                format!("{width}'h{}", tok.replace('_', ""))
            };
            if let (true, Some(v)) = (in_window, hdl_ir::verilog_lower::parse_int_literal(&lit)) {
                if (addr as usize) >= depth && !warned {
                    warned = true;
                    self.mem_task_msg(
                        format!(
                            "'{fname}': address {addr:#x} beyond memory depth {depth}; \
                             extending with x"
                        ),
                        MessageSeverity::Warning,
                    );
                }
                while self.mems[sig].len() <= addr as usize {
                    self.mems[sig].push(Value::x(width));
                }
                self.mems[sig][addr as usize] = v.resize(width);
            }
            addr += 1;
        }
        // Word writes bypass `set_sig` — one dirty mark for the whole load
        // so assigns reading the memory re-evaluate (see sim/depend.rs).
        self.dirty_sigs.push(sig as SigId);
    }

    /// $writememh/$writememb (LRM 21.4): write the memory words to a file —
    /// data words 8 per line, with an `@hex` address directive whenever the
    /// address is not the previous word plus one (a contiguous dump starts
    /// with no directive, so a read-back can begin at a chosen START).
    /// Words outside [start, finish] are skipped.
    pub(super) fn write_mem_file(
        &mut self,
        mem: &SigId,
        fname: &str,
        binary: bool,
        range: (Option<u64>, Option<u64>),
    ) {
        let sig = *mem as usize;
        let fmt = if binary { "b" } else { "h" };
        let mut out = String::new();
        let mut row = 0usize;
        let mut prev: Option<u64> = None;
        for (i, v) in self.mems[sig].iter().enumerate() {
            let a = i as u64;
            if !(range.0.is_none_or(|s| a >= s) && range.1.is_none_or(|f| a <= f)) {
                continue;
            }
            if row == 8 || prev.is_some_and(|p| p + 1 != a) || (prev.is_none() && a != 0) {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!("@{a:x}\n"));
                row = 0;
            }
            out.push_str(&v.display(fmt));
            out.push(' ');
            row += 1;
            prev = Some(a);
        }
        if let Err(e) = std::fs::write(fname, out) {
            self.mem_task_msg(
                format!("cannot write memory file '{fname}': {e}"),
                MessageSeverity::Error,
            );
        }
    }

    /// Message for a memory load/store task, at the current time.
    pub(super) fn mem_task_msg(&mut self, text: String, severity: MessageSeverity) {
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text,
            time_fs: self.time,
            span: None,
            severity: Some(severity),
        });
    }
}
