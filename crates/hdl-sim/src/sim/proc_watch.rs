//! The process side of `--watch`: a name that matches no signal may match
//! a process, and the watch then traces that process's activations — the
//! wake reason, the executed statement lines, and its signal/variable
//! writes (attributed in `observe.rs`'s change lines). Child module of
//! `sim` so it can read the kernel's private fields, the same pattern as
//! `sim/observe.rs`.

use super::Simulator;
use hdl_ir::fmt_time;
use hdl_syntax::expect_invariant;

/// The process side of `--watch`. `mask`/`any` keep the hot-path gates
/// (`set_sig`'s writer attribution, `exec_spanned`'s line print) at one
/// bool read.
#[derive(Default)]
pub(super) struct ProcWatch {
    /// Watched processes: (proc id, display name), resolved when
    /// `set_watch` arms it.
    pub(super) procs: Vec<(u32, String)>,
    /// proc id → watched, parallel to `flat.procs`.
    pub(super) mask: Vec<bool>,
    /// `!procs.is_empty()`, precomputed for the hot gates.
    pub(super) any: bool,
    /// Wake reason recorded when a watched process is queued (signal edge,
    /// time event, timeout, initial drain) and printed on its next
    /// activation line; removed on print.
    wake: std::collections::HashMap<u32, String>,
}

impl Simulator {
    /// Hierarchical process entries: `(pid, name, origin)` in elaboration
    /// order. The name is `<scope>.<name>` — the enclosing scope's instance
    /// path (exactly the signal-name prefix) plus the process's source
    /// label (`lbl : process ...`) when it has one, else a 1-based
    /// per-scope counter in elaboration order (`p<N>`) — so a process name
    /// reads like the signal names of the same scope. Duplicate labels in
    /// one scope (illegal VHDL, defensive) get `_2`-style suffixes. The
    /// origin is the lowerer's location string (`process #2 at
    /// file.vhd:194` for VHDL, the Verilog construct for Verilog). Backs
    /// `--list-processes` and process resolution; not a hot path (armed
    /// once).
    pub fn process_entries(&self) -> Vec<(u32, String, &str)> {
        // Per scope: the next anonymous ordinal and the labels used so far.
        let mut ord: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let mut used: std::collections::HashMap<&str, std::collections::HashSet<String>> =
            std::collections::HashMap::new();
        self.flat
            .procs
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = if p.label.is_empty() {
                    let n = ord.entry(p.scope.as_str()).or_insert(1);
                    let name = format!("p{n}");
                    *n += 1;
                    name
                } else {
                    let u = used.entry(p.scope.as_str()).or_default();
                    if u.contains(&p.label) {
                        // Duplicate label in one scope (illegal VHDL,
                        // defensive): disambiguate by anonymous ordinal.
                        let n = ord.entry(p.scope.as_str()).or_insert(1);
                        let name = format!("{}_{}", p.label, *n + 1);
                        *n += 1;
                        name
                    } else {
                        u.insert(p.label.clone());
                        p.label.clone()
                    }
                };
                let full = if p.scope.is_empty() {
                    name
                } else {
                    format!("{}.{}", p.scope, name)
                };
                (i as u32, full, p.origin.as_str())
            })
            .collect()
    }

    /// Process names with origins, sorted with duplicates removed — the
    /// same shape as [`Simulator::signal_names`], for `run --list-processes`.
    pub fn process_names(&self) -> Vec<(String, String)> {
        let mut names: Vec<(String, String)> = self
            .process_entries()
            .into_iter()
            .map(|(_, n, o)| (n, o.to_string()))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Resolve one name pattern against the process list: exact match or
    /// dot-suffix match, case-insensitive — the same rule as the signal
    /// resolution. Empty when nothing matches.
    pub(super) fn resolve_process_pattern(&self, name: &str) -> Vec<(u32, String)> {
        let key = name.to_ascii_lowercase();
        let entries = self.process_entries();
        let exact: Vec<(u32, String)> = entries
            .iter()
            .filter(|(_, n, _)| n.to_ascii_lowercase() == key)
            .map(|(pid, n, _)| (*pid, n.clone()))
            .collect();
        if !exact.is_empty() {
            return exact;
        }
        let suffix = format!(".{key}");
        entries
            .iter()
            .filter(|(_, n, _)| n.to_ascii_lowercase().ends_with(&suffix))
            .map(|(pid, n, _)| (*pid, n.clone()))
            .collect()
    }

    /// Whether a watched process is running — the writer-attribution gate
    /// for change lines and the line-print gate for `exec_spanned`.
    pub(super) fn cur_proc_watched(&self) -> bool {
        if !self.proc_watch.any {
            return false;
        }
        self.cur_proc.is_some_and(|p| {
            self.proc_watch
                .mask
                .get(p as usize)
                .copied()
                .unwrap_or(false)
        })
    }

    /// Display name of a watched process, empty when it is not watched.
    pub(super) fn watched_proc_name(&self, pid: u32) -> String {
        self.proc_watch
            .procs
            .iter()
            .find(|(p, _)| *p == pid)
            .map(|(_, n)| n.clone())
            .unwrap_or_default()
    }

    /// Record why a watched process was queued; `watch_proc_activate`
    /// prints (and clears) it on the next activation line. No-op unless
    /// the process is watched — the wake sites call this unconditionally.
    pub(super) fn note_wake(&mut self, pid: u32, reason: String) {
        if !self.proc_watch.any || !self.owns_proc(pid) {
            return;
        }
        if self
            .proc_watch
            .mask
            .get(pid as usize)
            .copied()
            .unwrap_or(false)
        {
            self.proc_watch.wake.insert(pid, reason);
        }
    }

    /// The `proc <name> wake=<reason>` line printed when a watched process
    /// starts an activation (`run_proc`). The reason comes from
    /// [`Self::note_wake`]; a wake path that records nothing (all of them
    /// are covered, this is the belt) prints `wake=?`.
    pub(super) fn watch_proc_activate(&mut self, pid: u32) {
        if !self.watch_take_line() {
            return;
        }
        let reason = self
            .proc_watch
            .wake
            .remove(&pid)
            .unwrap_or_else(|| "?".to_string());
        eprintln!(
            "watch t={} d{} proc {} wake={}",
            fmt_time(self.time),
            self.delta_no,
            self.watched_proc_name(pid),
            reason
        );
    }

    /// The `proc <name> line <file:line>` line for each statement a watched
    /// process executes (`exec_spanned`). Shared line budget with the
    /// signal-watch lines.
    pub(super) fn watch_proc_stmt(&mut self, pid: u32, span: hdl_syntax::source::Span) {
        if !self.watch_take_line() {
            return;
        }
        let loc = match &self.span_index {
            Some(idx) => idx.locate(span),
            None => format!("file{}:{}", span.file.0, span.end),
        };
        eprintln!(
            "watch t={} d{} proc {} line {}",
            fmt_time(self.time),
            self.delta_no,
            self.watched_proc_name(pid),
            loc
        );
    }

    /// rustc-style help for an unmatched `--watch` name, over the process
    /// list — the same ranking as the signal suggestions but pointing at
    /// `--list-processes`. Empty only when there are no processes.
    pub(super) fn proc_suggestions(&self, cand: &str) -> String {
        let names = self.process_entries();
        if names.is_empty() {
            return String::new();
        }
        let key = cand.to_ascii_lowercase();
        let last = key.rsplit('.').next().unwrap_or(&key).to_string();
        let max_d = (key.len() / 3).max(3);
        let mut cands: Vec<(u8, usize, &str)> = Vec::new();
        for (_, n, _) in &names {
            let ln = n.to_ascii_lowercase();
            let nlast = ln.rsplit('.').next().unwrap_or(&ln);
            let dc = hdl_ir::levenshtein_bounded(&last, nlast, max_d);
            if dc <= max_d {
                cands.push((1, dc, n));
            } else {
                let df = hdl_ir::levenshtein_bounded(&key, &ln, max_d);
                if df <= max_d {
                    cands.push((2, df, n));
                }
            }
        }
        cands.sort();
        let shown: Vec<&str> = cands.iter().take(3).map(|(_, _, n)| *n).collect();
        let mut out = String::new();
        match shown.len() {
            0 => {}
            1 => out.push_str(&format!("did you mean process '{}'?", shown[0])),
            _ => {
                let (last_one, rest) = expect_invariant!(
                    shown.split_last(),
                    "the 0- and 1-length arms are handled above"
                );
                out.push_str(&format!(
                    "did you mean process {} or '{}'?",
                    rest.iter()
                        .map(|s| format!("'{s}'"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    last_one
                ));
            }
        }
        if out.is_empty() {
            out.push_str("note: run with --list-processes to print all process names");
        }
        out
    }
}
