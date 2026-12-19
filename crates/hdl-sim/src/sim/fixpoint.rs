//! The continuous-assign fixpoint: wavefront re-evaluation of exactly the
//! assigns whose inputs changed (worklist index in `sim/depend.rs`), with
//! the runaway/interrupt checks that keep a non-converging design from
//! grinding. This is the only place that owns the `expr_memo` arming
//! contract for assign trees — see the notes inline and
//! `sim/type_flags.rs`.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::fmt_time;
use hdl_ir::value::{Value, VDASH, VH, VL, VU, VW};
use hdl_ir::Expr;

/// Per-bit std_ulogic resolution (LRM 4.3.2 / std_logic_1164 table).
/// Symmetric in `a`/`b`. Value constants: V0=0 V1=1 VX=2 VZ=3 VW=4 VL=5 VH=6 VDASH=7 VU=8.
fn resolve_std_ulogic_bit(a: u8, b: u8) -> u8 {
    use hdl_ir::value::*;
    // U dominates everything.
    if a == VU || b == VU {
        return VU;
    }
    // '-' is absorbed by everything except U (handled above).
    if a == VDASH {
        return b;
    }
    if b == VDASH {
        return a;
    }
    // X propagates against anything except 0/1 (strong wins) and Z/W/L/H.
    if a == VX {
        return match b {
            V0 | V1 => b,
            _ => VX,
        };
    }
    if b == VX {
        return match a {
            V0 | V1 => a,
            _ => VX,
        };
    }
    // Strong values dominate weak ones; 0 vs 1 -> X, same strong -> itself.
    if a == V0 || a == V1 {
        return if b == a {
            a
        } else if b == V0 || b == V1 {
            VX
        } else {
            a
        };
    }
    if b == V0 || b == V1 {
        return b;
    }
    // Remaining: Z, W, L, H. Z is the identity for weak values.
    if a == VZ {
        return b;
    }
    if b == VZ {
        return a;
    }
    // W is weaker than L/H; L vs H -> X.
    if a == VW {
        return b;
    }
    if b == VW {
        return a;
    }
    if a == b {
        return a;
    }
    VX
}

/// Resolve two driver values per bit for a multi-driven resolved signal.
fn resolve_std_ulogic_vec(a: &Value, b: &Value) -> Value {
    let w = a.width().max(b.width());
    let a = a.resize(w);
    let b = b.resize(w);
    let bits: Vec<u8> = (0..w)
        .map(|i| resolve_std_ulogic_bit(a.bit(i), b.bit(i)))
        .collect();
    Value::from_bits(bits)
}

/// Why the assign sweep stopped early: the runaway-call latch (whose
/// report clears the sentinel proc id) or an external interrupt (whose
/// dump keeps naming the sweep).
enum FixStop {
    Runaway,
    Interrupt,
}

impl Simulator {
    /// Evaluate the continuous assigns until stable, worklist-style: each
    /// wavefront re-evaluates exactly the assigns reading a signal that
    /// changed in the previous wavefront (plus eager assigns, plus
    /// everything on the first settle), instead of sweeping every assign
    /// until a full change-free pass. Returns true if any signal changed
    /// (which may have scheduled processes).
    pub(super) fn eval_assigns_fixpoint(&mut self) -> bool {
        // Idle fast-out: no assigns, no PCAs, nothing dirtied since the
        // last settle, and the first settle already happened — there is
        // nothing to evaluate. Skips the entire setup (cur_proc/cur_span
        // saves, expr_memo swap, index check, epoch bump) on the hot path.
        if self.flat.assigns.is_empty()
            && self.proc_assigns.is_empty()
            && self.dirty_sigs.is_empty()
            && self.assigns_ever_settled
        {
            return false;
        }
        self.cur_proc = Some(u32::MAX);
        // The sweep is not a source statement: messages emitted here must not
        // inherit the last process statement's span.
        self.cur_span = None;
        self.fn_calls.set(0); // per-fixpoint call budget (see run_func)
                              // Assign expressions are `flat`-owned — evaluated by reference on
                              // every wavefront, so their type flags memoize across delta cycles.
        let saved_memo = self.expr_memo.replace(true);
        self.ensure_assign_index();
        // The first settle uses the wavefront path: its multi-sweep,
        // index-order evaluation is what delivers the LRM initialization
        // semantics (same-delta readers observe mirrored defaults, not
        // fully-propagated values). The static schedule's single
        // topological pass would propagate everything before any process
        // runs, breaking t=0 read ordering. From the second settle on,
        // the design is in steady state and the static schedule is safe.
        if self.static_sched.ok && self.proc_assigns.is_empty() && self.assigns_ever_settled {
            return self.eval_assigns_static(saved_memo);
        }
        // The wavefront buffer is the kernel's scratch, put back at every
        // exit so the next fixpoint reuses it instead of allocating.
        let mut wave = std::mem::take(&mut self.wave_scratch);
        self.fixpoint_loop(&mut wave, saved_memo)
    }

    /// Single-pass static-schedule evaluation (Verilator-style static
    /// ordering): seed the pending set from the dirty signals, then
    /// evaluate pending assigns in topological rank order. Evaluating an
    /// assign can only dirty signals read by *higher-rank* assigns (rank
    /// is longest-path from sources), so each assign is evaluated exactly
    /// once and one pass converges — no wavefront iteration, no
    /// sort+dedup. Dedup is an O(1) generation-stamp test per assign.
    ///
    /// Only called after the first settle (the first settle always uses
    /// the wavefront path for LRM init semantics), so seeding is always
    /// from dirty signals — never "evaluate everything".
    ///
    /// Returns true if any signal changed (which may have scheduled
    /// processes). Restores `expr_memo` and `static_sched.buckets` on
    /// every exit.
    fn eval_assigns_static(&mut self, saved_memo: bool) -> bool {
        self.static_sched.epoch += 1;
        let epoch = self.static_sched.epoch;
        let dirty = std::mem::take(&mut self.dirty_sigs);
        let mut any_pending = false;
        for &s in &dirty {
            if (s as usize) < self.sig_dependents.len() {
                for &ai in &self.sig_dependents[s as usize] {
                    if self.static_sched.stamp[ai] != epoch {
                        self.static_sched.stamp[ai] = epoch;
                        any_pending = true;
                    }
                }
            }
        }
        // Nothing seeded and nothing in flight: skip the bucket scan
        // entirely (the common case between events on idle designs).
        if !any_pending {
            self.cur_proc = None;
            self.expr_memo.set(saved_memo);
            return false;
        }
        // Take the buckets out so the loop can call &mut self methods;
        // restored below on every exit.
        let buckets = std::mem::take(&mut self.static_sched.buckets);
        let result = self.static_pass(&buckets, epoch);
        self.static_sched.buckets = buckets;
        self.cur_proc = None;
        self.expr_memo.set(saved_memo);
        result
    }

    /// The rank-ordered evaluation loop of [`Self::eval_assigns_static`].
    /// After each rank bucket, harvest the signals dirtied during that
    /// bucket and stamp their dependents — all of which have strictly
    /// higher rank, so they are reached later in the same pass.
    fn static_pass(&mut self, buckets: &[Vec<usize>], epoch: u64) -> bool {
        let mut any = false;
        let mut n_changed = 0u64;
        let mut evals = 0u64;
        self.fix_sweep = 1;
        for bucket in buckets {
            for &ai in bucket {
                if self.static_sched.stamp[ai] != epoch {
                    continue;
                }
                if self.fix_eval_assign(ai, &mut n_changed) {
                    any = true;
                }
                evals += 1;
                if evals % 64 == 0 {
                    self.fix_changed = n_changed;
                    if self.report_fn_runaway() || self.stop_requested() {
                        return any;
                    }
                    self.maybe_heartbeat();
                }
            }
            if !self.dirty_sigs.is_empty() {
                let new_dirty = std::mem::take(&mut self.dirty_sigs);
                for s in new_dirty {
                    if (s as usize) < self.sig_dependents.len() {
                        for &dep in &self.sig_dependents[s as usize] {
                            self.static_sched.stamp[dep] = epoch;
                        }
                    }
                }
            }
        }
        self.fix_changed = n_changed;
        any
    }

    /// The sweep loop of [`Simulator::eval_assigns_fixpoint`], split out to
    /// stay under the standards line limit. Puts `wave` back into
    /// `wave_scratch` on every exit; returns whether any signal changed.
    fn fixpoint_loop(&mut self, wave: &mut Vec<usize>, saved_memo: bool) -> bool {
        let mut any = false;
        let mut evals = 0u64;
        let mut pca_wave: Vec<usize> = Vec::new();
        // Designs without procedural continuous assigns skip the PCA
        // wavefront entirely (the common case).
        let has_pcas = !self.proc_assigns.is_empty();
        // Wavefront 0: assigns reading anything written since the last
        // settle; the first settle after construction or checkpoint restore
        // evaluates everything (initial values bypass `set_sig`).
        let mut dirty = std::mem::take(&mut self.dirty_sigs);
        let all = !std::mem::replace(&mut self.assigns_ever_settled, true);
        self.fill_wavefront(&dirty, all, wave);
        if has_pcas {
            self.fill_pca_wavefront(&dirty, all, &mut pca_wave);
        }
        for sweep in 0..10_000 {
            self.delta_guard += 1;
            self.fix_sweep = sweep as u64 + 1;
            self.maybe_heartbeat();
            let mut changed = false;
            let mut n_changed = 0u64;
            if let Some(stop) = self.eval_wave(wave, &mut evals, &mut changed, &mut n_changed) {
                return self.fix_stop(stop, wave, saved_memo, any);
            }
            if has_pcas && self.run_pcas(&pca_wave, &mut n_changed) {
                changed = true;
            }
            self.fix_changed = n_changed;
            any |= changed;
            if !changed {
                self.cur_proc = None;
                self.expr_memo.set(saved_memo);
                self.wave_scratch = std::mem::take(wave);
                return any;
            }
            dirty = std::mem::take(&mut self.dirty_sigs);
            self.fill_wavefront(&dirty, false, wave);
            if has_pcas {
                self.fill_pca_wavefront(&dirty, false, &mut pca_wave);
            }
        }
        self.expr_memo.set(saved_memo);
        self.wave_scratch = std::mem::take(wave);
        self.fail_comb_loop();
        any
    }

    /// Unwind a runaway/interrupt guard: restore the flag memo, park the
    /// wavefront buffer, and apply the stop-specific proc fixup. Runaway
    /// clears the sentinel proc so the report is not attributed to the
    /// wavefront; an interrupt keeps it so the dump names the wavefront.
    fn fix_stop(
        &mut self,
        stop: FixStop,
        wave: &mut Vec<usize>,
        saved_memo: bool,
        any: bool,
    ) -> bool {
        if matches!(stop, FixStop::Runaway) {
            self.cur_proc = None;
        }
        self.expr_memo.set(saved_memo);
        self.wave_scratch = std::mem::take(wave);
        any
    }

    /// One wavefront of procedural continuous assigns (LRM 9.2.2): only the
    /// registrations whose dependence set intersects the dirty signals (see
    /// `fill_pca_wavefront`). Their trees are runtime-registered clones —
    /// removed by `deassign`, re-cloned on re-`assign` — not flat-stable,
    /// so they walk uncached (see sim/type_flags.rs).
    fn run_pcas(&mut self, pca_wave: &[usize], n_changed: &mut u64) -> bool {
        let pca_memo = self.expr_memo.replace(false);
        let pca_stable = self.stable_trees.replace(false);
        let changed = self.eval_proc_assigns(pca_wave, n_changed);
        self.expr_memo.set(pca_memo);
        self.stable_trees.set(pca_stable);
        changed
    }

    /// One wavefront of the fixpoint: evaluate its assigns in order, with
    /// the runaway/interrupt guard every 64 evaluations. Returns the stop
    /// reason when a guard fired (the caller unwinds and reports); changed
    /// writes accumulate into `n_changed` / `changed`.
    fn eval_wave(
        &mut self,
        wave: &[usize],
        evals: &mut u64,
        changed: &mut bool,
        n_changed: &mut u64,
    ) -> Option<FixStop> {
        for &ai in wave {
            if self.fix_eval_assign(ai, n_changed) {
                *changed = true;
            }
            *evals += 1;
            // A non-converging fixpoint whose assigns call heavy functions
            // would grind through all 10_000 wavefronts before the pump can
            // report the latched runaway-call budget — surface it mid-wave
            // (a check per 64 evals is cheap).
            if *evals % 64 == 0 {
                match self.fix_sweep_guard(*n_changed) {
                    Some(stop) => return Some(stop),
                    None => self.maybe_heartbeat(),
                }
            }
        }
        None
    }

    /// Evaluate one continuous assign and write its target. Returns true
    /// when the write changed a signal.
    fn fix_eval_assign(&mut self, ai: usize, n_changed: &mut u64) -> bool {
        let a = &self.flat.assigns[ai];
        let rhs = self.eval_assign_rhs(&a.lhs, &a.rhs, None);
        let rhs = self.convert_for_target(&a.lhs, &a.rhs, rhs, None);
        if !self.trace_assigns.is_empty() {
            self.assign_trace_eval(ai, &a.lhs, &a.rhs, &rhs);
        }
        let lhs = a.lhs.clone();
        // Multi-driven (resolved-subtype) signal: store this driver's value
        // in its slot, re-resolve all drivers, write the effective value.
        let rhs = match &lhs {
            Expr::Sig(s) => self.resolve_multi_driver(ai, *s as usize, rhs),
            _ => rhs,
        };
        // A user-resolved signal is written with the RESOLVED value via
        // `set_sig_force` — routing it through `assign_to` would re-enter
        // the procedural-driver interception in `apply_whole_assign`.
        let changed = if let Expr::Sig(s) = &lhs {
            if self.flat.signals[*s as usize].res_fn.is_some() {
                self.set_sig_force(*s, rhs)
            } else {
                self.assign_to(&lhs, rhs, None)
            }
        } else {
            self.assign_to(&lhs, rhs, None)
        };
        if changed {
            *n_changed += 1;
            true
        } else {
            false
        }
    }

    /// Multi-driven (resolved-subtype) signal: store this assign's value in
    /// its driver slot and re-resolve. A USER resolution function gets all
    /// driver values; otherwise 9-state metavalue drivers resolve through
    /// std_logic's table and pure 4-state nets keep last-write-wins.
    fn resolve_multi_driver(&mut self, ai: usize, s: usize, rhs: Value) -> Value {
        if s >= self.multi_driven.len() || !self.multi_driven[s] {
            return rhs;
        }
        let Some(slot) = self.driver_assigns[s].iter().position(|&x| x == ai) else {
            return rhs;
        };
        let w = self.driver_vals[s][slot].width();
        self.driver_vals[s][slot] = rhs.resize(w);
        if let Some(rf) = self.flat.signals[s].res_fn.clone() {
            self.driver_written[s][slot] = true;
            // A user fn that cannot be invoked (e.g. the ieee `resolved`
            // table, whose unconstrained-array formal the packed literal
            // does not match) falls through to the built-in 9-state table.
            if let Some(v) = self.resolve_with_user_fn(s, &rf) {
                return v;
            }
        }
        let has_meta = self.driver_vals[s].iter().any(|v| {
            v.bits()
                .iter()
                .any(|&b| matches!(b, VW | VL | VH | VU | VDASH))
        });
        if has_meta {
            let mut acc = self.driver_vals[s][0].clone();
            for v in &self.driver_vals[s][1..] {
                acc = resolve_std_ulogic_vec(&acc, v);
            }
            acc
        } else {
            rhs
        }
    }

    /// Resolve a multi-driven signal through its user resolution function:
    /// pack every driver's current value into one array literal (element 0
    /// at the LSB end, matching the shape bind's ascending 0 to n-1 range)
    /// and run the function; its return value is the resolved value.
    pub(super) fn resolve_with_user_fn(&mut self, s: usize, fname: &str) -> Option<Value> {
        // Drivers: every continuous-assign slot that has written, plus the
        // latest procedural write, in that order.
        let mut vals: Vec<Value> = (0..self.driver_vals[s].len())
            .filter(|&i| self.driver_written[s].get(i).copied().unwrap_or(false))
            .map(|i| self.driver_vals[s][i].clone())
            .collect();
        if let Some(pv) = &self.proc_driver[s] {
            vals.push(pv.clone());
        }
        let n = vals.len();
        if n == 0 {
            return None;
        }
        let ew = vals[0].width().max(1);
        let mut bits: Vec<_> = Vec::with_capacity(n * ew);
        for v in &vals {
            bits.extend(v.bits().iter().copied());
        }
        let packed = Value::from_bits(bits);
        let zero = Expr::Lit(Value::from_u64(32, 0));
        let size = Expr::Lit(Value::from_u64(32, n as u64));
        let one = Expr::Lit(Value::from_u64(32, 1));
        let shapes = vec![hdl_ir::ShapeBind {
            formal: 0,
            lo: zero,
            asc: one,
            dims: vec![(Expr::Lit(Value::from_u64(32, 0)), size)],
            ty: String::new(),
        }];
        let args = vec![Expr::Lit(packed)];
        let fi = self.func_match(fname, &args, None)?;
        let r = self.run_func(fi, &args, &shapes, None);
        let w = self.flat.signals[s].width.max(1);
        Some(r.resize(w))
    }

    /// Mid-sweep budget/interrupt guard (checked every 64 assigns): the
    /// latched runaway-call budget or an external interrupt. `None` = keep
    /// sweeping.
    fn fix_sweep_guard(&mut self, n_changed: u64) -> Option<FixStop> {
        self.fix_changed = n_changed;
        if self.report_fn_runaway() {
            return Some(FixStop::Runaway);
        }
        // Tripped loop guards surface mid-sweep (a runaway while-loop's
        // 2s per call otherwise hides inside one 54207-assign wavefront).
        self.report_loop_guards();
        if self.stop_requested() {
            return Some(FixStop::Interrupt);
        }
        None
    }

    /// One wavefront of the active procedural continuous assignments
    /// (LRM 9.2.2), selected by `fill_pca_wavefront`. Appends the number of
    /// changed writes to `n_changed`; returns true when any signal changed
    /// (which may have scheduled processes).
    fn eval_proc_assigns(&mut self, wave: &[usize], n_changed: &mut u64) -> bool {
        let mut changed = false;
        for &pi in wave {
            let (_, lhs, rhs) = self.proc_assigns[pi].clone();
            let v = self.eval_assign_rhs(&lhs, &rhs, None);
            let v = self.convert_for_target(&lhs, &rhs, v, None);
            if self.assign_to(&lhs, v, None) {
                changed = true;
                *n_changed += 1;
            }
        }
        changed
    }

    /// Report unconverged continuous assigns: the combinational-loop guard.
    /// An unbounded failure would otherwise spin the delta loop forever
    /// without time ever advancing (so --max-time could not stop it).
    fn fail_comb_loop(&mut self) {
        self.cur_proc = None;
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!(
                "error: combinational loop detected at t={} — continuous assignments never settle (a signal's value feeds back into its own RHS with no clock in between); simulation stopped\n",
                fmt_time(self.time)
            ),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
        });
        self.stopped = true;
        self.error_stopped = true;
    }
}
