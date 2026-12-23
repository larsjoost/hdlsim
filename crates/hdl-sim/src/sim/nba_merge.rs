//! The same-delta NBA merge (`apply_nba_region`'s folding half): pending
//! transactions from one driver on one flat signal fold into one projected
//! value — LRM 8.4.1 projected waveforms. A later transaction replaces
//! earlier ones over the range it covers (a whole-vector transaction
//! covers every bit), so the last transaction scheduled for each element
//! wins and the signal updates once; the superseded intermediate values
//! are never observable.
//!
//! Transactions that do not statically name one flat signal (memory
//! words/slices, concatenations, nested bases, dynamic bounds) apply on
//! the standard `assign_to` path in schedule order, which flushes the open
//! group first — so merged groups and direct writes always interleave in
//! exactly the order they were scheduled. Only the *same-delta* batch is
//! merged: transactions scheduled in a later delta (or later timestamp)
//! land in a fresh batch and win over an earlier batch's result, and
//! different drivers keep their own groups (resolved signals re-resolve
//! over the per-driver values as before).
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::Value;
use hdl_ir::Expr;

/// One pending same-delta NBA transaction: what to write and the driver
/// (owning process) that scheduled it. Same-delta assignments push here
/// directly; delayed transactions land as `Ev::Nba`/`Ev::NbaExpr` on the
/// time wheel and move into the pending list when their time arrives (see
/// `advance_time`). The list keeps scheduling order across both kinds —
/// `apply_nba_region` merges each driver's transactions per LRM 8.4.1
/// projected waveforms (see `sim/nba_merge.rs`).
#[derive(Clone, Debug)]
pub(super) enum NbaTxn {
    /// Whole-signal write (the scalar NBA fast path).
    Nba(FlatSigId, Value, Option<u32>),
    /// Target-expression write (element/part/concat/memory), applied via
    /// `assign_to` on the concretized target.
    NbaExpr(Expr, Value, Option<u32>),
}

/// How [`Simulator::apply_nba_region`] processes one pending transaction
/// (see [`Simulator::nba_plan`]).
pub(super) enum NbaPlan {
    /// Fold into the open per-driver group for `sig`: `overlay` describes
    /// the bits the transaction covers.
    Fold {
        drv: Option<u32>,
        sig: FlatSigId,
        overlay: NbaOverlay,
    },
    /// A whole-signal write applied on its own, flushing the open group
    /// first (memory-backed distribution).
    Whole(FlatSigId, Value, Option<u32>),
    /// A target-expression write applied on its own via `assign_to`,
    /// flushing the open group first.
    Target(Expr, Value, Option<u32>),
}

/// The bits one foldable transaction covers.
pub(super) enum NbaOverlay {
    /// Every bit: the folded value becomes `v`.
    Whole(Value),
    /// Bit range `[lsb..=msb]`: overlay `v`'s low bits, clamped to the
    /// signal (see `clamp_slice_bounds`); a bit write is `msb == lsb`.
    Range { msb: usize, lsb: usize, v: Value },
}

/// One open merge group: consecutive pending transactions from one driver
/// on one flat signal, folded into the driver's projected value. Held by
/// the NBA region (`apply_nba_region`); built and folded here.
pub(super) struct NbaGroup {
    drv: Option<u32>,
    sig: FlatSigId,
    folded: Value,
}

impl NbaGroup {
    /// Overlay one transaction's covered bits: a whole transaction
    /// replaces the folded value, a range transaction its bits — the
    /// last transaction scheduled for each element wins.
    fn overlay(&mut self, o: NbaOverlay) {
        match o {
            NbaOverlay::Whole(v) => self.folded = v,
            NbaOverlay::Range { msb, lsb, v } => {
                let v = v.resize(msb - lsb + 1);
                for j in 0..=(msb - lsb) {
                    self.folded.set_bit(lsb + j, v.bit(j));
                }
            }
        }
    }
}

impl Simulator {
    /// Classify one pending transaction for the same-delta merge: foldable
    /// when it statically names one flat (non-memory) signal's bit range
    /// with static bounds, applied on the standard path otherwise.
    pub(super) fn nba_plan(&self, txn: NbaTxn) -> NbaPlan {
        match txn {
            NbaTxn::Nba(sig, v, drv) if !self.is_mem[sig as usize] => NbaPlan::Fold {
                drv,
                sig,
                overlay: NbaOverlay::Whole(v),
            },
            // A memory-backed whole write distributes across words — not
            // one flat value to fold.
            NbaTxn::Nba(sig, v, drv) => NbaPlan::Whole(sig, v, drv),
            NbaTxn::NbaExpr(lhs, v, drv) => match self.nba_overlay(&lhs, &v) {
                Some((sig, overlay)) => NbaPlan::Fold { drv, sig, overlay },
                None => NbaPlan::Target(lhs, v, drv),
            },
        }
    }

    /// Classify a concretized assignment target for the merge: `Some((sig,
    /// overlay))` when it statically names one flat (non-memory) signal's
    /// bit range with static bounds — a bare signal (whole write), a bit
    /// write (`sig(i)`), or a slice write (`sig(m downto l)`). `None` for
    /// memory words/slices, concatenations, nested bases, and dynamic
    /// bounds — anything the standard `assign_to` path must interpret.
    fn nba_overlay(&self, lhs: &Expr, v: &Value) -> Option<(FlatSigId, NbaOverlay)> {
        let foldable = |s: u32| (!self.is_mem[s as usize]).then_some(s as FlatSigId);
        match lhs {
            // Defensive: the scalar fast path takes bare signals; one
            // reaching the expression list is still a whole write.
            Expr::Sig(s) => foldable(*s).map(|sig| (sig, NbaOverlay::Whole(v.clone()))),
            Expr::Idx { e, i } => match e.as_ref() {
                Expr::Sig(s) => foldable(*s).and_then(|sig| {
                    lit_index(i).map(|a| {
                        (
                            sig,
                            NbaOverlay::Range {
                                msb: a,
                                lsb: a,
                                v: v.clone(),
                            },
                        )
                    })
                }),
                _ => None,
            },
            Expr::Sel { e, msb, lsb } => match e.as_ref() {
                Expr::Sig(s) => foldable(*s).and_then(|sig| {
                    let (m, l) = (lit_index(msb)?, lit_index(lsb)?);
                    super::clamp_slice_bounds(m, l, self.vals[sig as usize].width()).map(
                        |(msb, lsb)| {
                            (
                                sig,
                                NbaOverlay::Range {
                                    msb,
                                    lsb,
                                    v: v.clone(),
                                },
                            )
                        },
                    )
                }),
                _ => None,
            },
            _ => None,
        }
    }

    /// Open a merge group for `(drv, sig)`: the fold base is the driver's
    /// own current value for a resolved signal (its resolution re-runs once
    /// when the group flushes, over the projected value) and the signal
    /// value otherwise.
    fn nba_group_open(&self, drv: Option<u32>, sig: FlatSigId) -> NbaGroup {
        let w = self.flat.signals[sig as usize].width.max(1);
        let base = if self.flat.signals[sig as usize].res_fn.is_some() {
            self.proc_driver[sig as usize]
                .clone()
                .unwrap_or_else(|| self.vals[sig as usize].clone())
        } else {
            self.vals[sig as usize].clone()
        };
        NbaGroup {
            drv,
            sig,
            folded: self.sig_fit_width(base, w, sig as usize),
        }
    }

    /// Fold one transaction into the open group, flushing first when it
    /// belongs to a different driver or signal.
    pub(super) fn nba_fold(
        &mut self,
        open: &mut Option<NbaGroup>,
        drv: Option<u32>,
        sig: FlatSigId,
        overlay: NbaOverlay,
    ) {
        match open {
            Some(g) if g.drv == drv && g.sig == sig => g.overlay(overlay),
            _ => {
                self.nba_flush(open);
                let mut g = self.nba_group_open(drv, sig);
                g.overlay(overlay);
                *open = Some(g);
            }
        }
    }

    /// Apply the open group's folded value as one signal update — the
    /// driver's projected waveform — keeping the writer's proc id for
    /// driver tracing.
    pub(super) fn nba_flush(&mut self, open: &mut Option<NbaGroup>) {
        if let Some(g) = open.take() {
            self.cur_proc = g.drv;
            self.apply_whole_assign(g.sig, g.folded);
        }
    }
}

/// A concretized bound expression: its literal value as a bit index.
/// `None` for anything dynamic (the merge then lets the standard path
/// interpret the target).
fn lit_index(e: &Expr) -> Option<usize> {
    match e {
        Expr::Lit(v) => v.to_u64().map(|a| a as usize),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{Observer, SimEvent};
    use hdl_ir::elab::{Flat, FlatSig, Scope};
    use hdl_ir::ir::SigKind;
    use hdl_ir::SigId;

    const W: usize = 2;
    const XX: u64 = u64::MAX;

    fn sig(name: &str, res_fn: Option<String>) -> FlatSig {
        FlatSig {
            name: name.to_string(),
            width: W,
            kind: SigKind::Wire,
            init: None,
            mem: None,
            scope: 0,
            signed: false,
            real_ranges: Vec::new(),
            res_fn,
            dims: Vec::new(),
            is_vhdl: false,
            origin: hdl_ir::ir::SignalOrigin::Normal,
        }
    }

    /// Two 2-bit signals ("aa", "bb"), both initialized to "11".
    fn sim() -> Simulator {
        let flat = Flat {
            signals: vec![sig("aa", None), sig("bb", None)],
            scopes: vec![Scope {
                name: String::new(),
                parent: None,
            }],
            ..Flat::default()
        };
        let mut sim = Simulator::new(flat);
        sim.vals[0] = Value::from_u64(W, 0b11);
        sim.vals[1] = Value::from_u64(W, 0b11);
        sim
    }

    type Changes = std::rc::Rc<std::cell::RefCell<Vec<(u32, u64, u64)>>>;

    /// Records (sig, old, new) of every signal change (X reads as u64::MAX).
    struct ChangeRec(Changes);

    impl Observer for ChangeRec {
        fn on_event(&mut self, ev: &SimEvent) {
            if let SimEvent::SignalChange { sig, old, new, .. } = ev {
                self.0.borrow_mut().push((
                    *sig,
                    old.to_u64().unwrap_or(XX),
                    new.to_u64().unwrap_or(XX),
                ));
            }
        }
        fn wants_stmt_exec(&self) -> bool {
            false
        }
    }

    fn whole(sig: u32, bits: u64, drv: Option<u32>) -> NbaTxn {
        NbaTxn::Nba(sig as FlatSigId, Value::from_u64(W, bits), drv)
    }

    /// `sig(a) <= bits`
    fn elem(sig: u32, a: usize, bits: u64, drv: Option<u32>) -> NbaTxn {
        NbaTxn::NbaExpr(
            Expr::Idx {
                e: Box::new(Expr::Sig(sig as SigId)),
                i: Box::new(Expr::Lit(Value::from_u64(32, a as u64))),
            },
            Value::from_u64(1, bits),
            drv,
        )
    }

    /// `sig(msb downto lsb) <= bits` (value width `msb - lsb + 1`)
    fn part(sig: u32, msb: usize, lsb: usize, bits: u64, drv: Option<u32>) -> NbaTxn {
        NbaTxn::NbaExpr(
            Expr::Sel {
                e: Box::new(Expr::Sig(sig as SigId)),
                msb: Box::new(Expr::Lit(Value::from_u64(32, msb as u64))),
                lsb: Box::new(Expr::Lit(Value::from_u64(32, lsb as u64))),
            },
            Value::from_u64(msb - lsb + 1, bits),
            drv,
        )
    }

    /// `{sig0, sig1} <= bits` (4-bit)
    fn concat(bits: u64, drv: Option<u32>) -> NbaTxn {
        NbaTxn::NbaExpr(
            Expr::Concat(vec![Expr::Sig(0), Expr::Sig(1)]),
            Value::from_u64(4, bits),
            drv,
        )
    }

    fn run(sim: &mut Simulator, txns: Vec<NbaTxn>) -> (Vec<u64>, Vec<u64>, Changes) {
        let rec: Changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        sim.add_observer(Box::new(ChangeRec(rec.clone())));
        sim.nba = txns;
        assert!(sim.apply_nba_region());
        let vals: Vec<u64> = sim.vals.iter().map(|v| v.to_u64().unwrap_or(XX)).collect();
        let news: Vec<u64> = rec.borrow().iter().map(|c| c.2).collect();
        (vals, news, rec)
    }

    #[test]
    fn whole_after_element_wins_every_bit() {
        // `pa <= "00"; pa(0) <= '1'; pa <= "00";` — the last whole
        // transaction overwrites the element's bit: pa = "00", one update.
        let mut sim = sim();
        let (vals, news, _) = run(
            &mut sim,
            vec![
                whole(0, 0b00, None),
                elem(0, 0, 1, None),
                whole(0, 0b00, None),
            ],
        );
        assert_eq!(vals[0], 0b00);
        assert_eq!(
            news,
            vec![0b00],
            "one merged update, no intermediate flicker"
        );
    }

    #[test]
    fn element_after_whole_wins_its_bit() {
        // `pb <= "00"; pb(0) <= '1';` — the element transaction is the
        // last one: pb = "01", one update.
        let mut sim = sim();
        let (vals, news, _) = run(&mut sim, vec![whole(0, 0b00, None), elem(0, 0, 1, None)]);
        assert_eq!(vals[0], 0b01);
        assert_eq!(news, vec![0b01]);
    }

    #[test]
    fn later_element_overrides_earlier_element() {
        // `pc <= "00"; pc(0) <= '1'; pc(0) <= '0';` — element over
        // element: pc = "00", one update.
        let mut sim = sim();
        let (vals, news, _) = run(
            &mut sim,
            vec![
                whole(0, 0b00, None),
                elem(0, 0, 1, None),
                elem(0, 0, 0, None),
            ],
        );
        assert_eq!(vals[0], 0b00);
        assert_eq!(news, vec![0b00]);
    }

    #[test]
    fn element_then_whole_overrides_the_element_bits() {
        // `pd(0) <= '1'; pd <= "10";` — the whole transaction following
        // the element transaction overwrites bit 0: pd = "10", one update.
        let mut sim = sim();
        let (vals, news, _) = run(&mut sim, vec![elem(0, 0, 1, None), whole(0, 0b10, None)]);
        assert_eq!(vals[0], 0b10);
        assert_eq!(news, vec![0b10]);
    }

    #[test]
    fn drivers_keep_their_own_transactions() {
        // Two processes: different drivers never merge — each transaction
        // applies and the target settles element-last.
        let mut sim = sim();
        let (vals, _, rec) = run(
            &mut sim,
            vec![whole(0, 0b00, Some(1)), elem(0, 0, 1, Some(2))],
        );
        assert_eq!(vals[0], 0b01);
        assert_eq!(rec.borrow().len(), 2, "one update per driver");
    }

    #[test]
    fn consecutive_whole_writes_on_different_signals_stay_separate() {
        // One driver on two signals: each signal gets its own group, so
        // each updates once.
        let mut sim = sim();
        let (vals, _, rec) = run(&mut sim, vec![whole(0, 0b00, None), whole(1, 0b01, None)]);
        assert_eq!(vals, vec![0b00, 0b01]);
        assert_eq!(rec.borrow().len(), 2);
    }

    #[test]
    fn direct_targets_apply_in_order_between_groups() {
        // A concatenation target (not foldable) applies in schedule order,
        // flushing the open group first; the element write after it
        // reopens its own group on the updated value.
        let mut sim = sim();
        let (vals, _, rec) = run(
            &mut sim,
            vec![
                whole(0, 0b00, None),
                concat(0b1010, None),
                elem(0, 0, 1, None),
            ],
        );
        assert_eq!(
            vals,
            vec![0b11, 0b10],
            "element write sees the concat's result"
        );
        assert_eq!(rec.borrow().len(), 4, "aa: 11->00->10->11, bb: 11->10");
    }

    #[test]
    fn later_part_write_wins_over_earlier_whole() {
        // A slice write scheduled after a whole write replaces it over its
        // range (the 2-bit slice covers every bit): "00", one update.
        let mut sim = sim();
        let (vals, news, _) = run(
            &mut sim,
            vec![whole(0, 0b11, None), part(0, 1, 0, 0b00, None)],
        );
        assert_eq!(vals[0], 0b00);
        assert_eq!(news, vec![0b00]);
    }

    #[test]
    fn whole_after_part_write_wins_its_bits() {
        // Reversed order: the later whole transaction wins over the
        // earlier slice write's range.
        let mut sim = sim();
        let (vals, news, _) = run(
            &mut sim,
            vec![part(0, 1, 0, 0b00, None), whole(0, 0b10, None)],
        );
        assert_eq!(vals[0], 0b10);
        assert_eq!(news, vec![0b10]);
    }

    #[test]
    fn resolved_signal_folds_on_the_driver_value() {
        // A resolved signal's group base is the driver's own value (not
        // the resolved signal value); the resolution re-runs once over the
        // projected value. The unknown resolution function falls back to
        // the folded value.
        let flat = Flat {
            signals: vec![sig("rr", Some("no_such_fn".to_string()))],
            scopes: vec![Scope {
                name: String::new(),
                parent: None,
            }],
            ..Flat::default()
        };
        let mut sim = Simulator::new(flat);
        sim.vals[0] = Value::from_u64(W, 0b11);
        sim.eval_assigns_fixpoint(); // sizes the driver tables
        sim.proc_driver[0] = Some(Value::from_u64(W, 0b01));
        let (vals, _, _) = run(&mut sim, vec![elem(0, 0, 0, None)]);
        assert_eq!(
            vals[0], 0b00,
            "folded on the driver value, not the resolved value"
        );
        assert_eq!(
            sim.proc_driver[0].as_ref().map(|v| v.to_u64()),
            Some(Some(0b00))
        );
    }

    #[test]
    fn out_of_bounds_slice_takes_the_standard_path() {
        // A slice entirely beyond the signal has no storage to change —
        // classified Direct and dropped by the slice write path, exactly
        // as a plain (unmerged) run would.
        let mut sim = sim();
        let (vals, _, rec) = run(&mut sim, vec![part(0, 5, 4, 0b11, None)]);
        assert_eq!(vals, vec![0b11, 0b11], "no signal changed");
        assert!(rec.borrow().is_empty());
    }
}
