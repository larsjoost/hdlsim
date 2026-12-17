//! Procedure `inout`/`out` formal copy-back: on return, a caller's `variable`
//! actual receives the formal's final value (LRM 1076 §4.3). Child module of
//! `sim` so it can reach the kernel's private assign/eval helpers.
//!
//! Two caller shapes exist. A nested call's actual names the caller's frame
//! slot (`Expr::Sig`) — whole, element (`v(i)`), or slice (`v(hi downto lo)`)
//! — spliced directly. A process-level call has no frame (process variables
//! are flat signals), so the write goes through the blocking `assign_to`,
//! immediate like the `:=` the caller would have written.

use hdl_ir::value::{Value, VX};
use hdl_ir::{ArgMode, Expr, FormalClass};

use super::Simulator;

impl Simulator {
    /// Copy each `inout`/`out` formal's final value back to its actual.
    /// `in` formals never copy back — the actual may be an expression.
    ///
    /// A `signal`-class formal skips the write-back at process level: every
    /// signal assignment in the body already forwarded to the actual as a
    /// delta-deferred update (see `forward_signal_formal_nba`), and writing
    /// the whole frame image here — inline, mid-drain — would additionally
    /// swallow the wake of any reader still queued for its initial run (the
    /// writer's `wake` finds it already in the active queue and drops the
    /// event). A nested call's actual is the caller's frame slot: the splice
    /// there is what carries the value outward, so it stays.
    pub(super) fn copy_back_formals(
        &mut self,
        modes: &[ArgMode],
        classes: &[FormalClass],
        args: &[Expr],
        lvals: &[Value],
        caller: Option<&mut Vec<Value>>,
    ) {
        let Some(frame) = caller else {
            for (i, a) in args.iter().enumerate() {
                if matches!(modes.get(i), Some(ArgMode::Inout | ArgMode::Out)) {
                    if classes.get(i) == Some(&FormalClass::Signal) {
                        continue;
                    }
                    if let Some(v) = lvals.get(i + 1) {
                        // A whole-signal actual expects the canonical element
                        // order, and the frame image is canonical too
                        // (element 'left at the MSB end — see `func_frame`),
                        // so the formal's final value moves across without
                        // conversion. A narrower actual (element/slice)
                        // carries a single element, whose internal bit order
                        // matches.
                        self.assign_to(a, v.clone(), None);
                    }
                }
            }
            return;
        };
        for (i, a) in args.iter().enumerate() {
            if matches!(modes.get(i), Some(ArgMode::Inout | ArgMode::Out)) {
                if let Some(v) = lvals.get(i + 1).cloned() {
                    self.copy_back_frame(a, v, frame);
                }
            }
        }
    }

    /// Splice one formal's final value into the caller's frame slot named by
    /// `actual` (whole slot, element, or slice; other expressions are not
    /// variable targets and cannot receive a copy-back).
    fn copy_back_frame(&mut self, actual: &Expr, v: Value, frame: &mut Vec<Value>) {
        let (base, hi_b, lo_b): (&Expr, &Expr, &Expr) = match actual {
            Expr::Sig(_) => (actual, actual, actual),
            Expr::Idx { e, i } => (e, i, i),
            Expr::Sel { e, msb, lsb } => (e, msb, lsb),
            _ => return,
        };
        let Expr::Sig(s) = base else { return };
        let s = *s as usize;
        if s >= frame.len() {
            return;
        }
        if matches!(actual, Expr::Sig(_)) {
            frame[s] = v.resize(frame[s].width().max(1));
            return;
        }
        // Element (`v(i)`) or slice (`v(hi downto lo)`) actual: splice at the
        // bounds as they evaluate now, growing the slot with X if needed.
        let (Some(m), Some(l)) = (
            self.eval_expr(hi_b, Some(frame)).to_u64(),
            self.eval_expr(lo_b, Some(frame)).to_u64(),
        ) else {
            return;
        };
        let (m, l) = (m as usize, l as usize);
        let w = if matches!(actual, Expr::Sel { .. }) {
            m.saturating_sub(l) + 1
        } else {
            v.width().max(1)
        };
        if frame[s].bits().len() < l + w {
            let mut bits = frame[s].bits().to_vec();
            bits.resize(l + w, VX);
            frame[s] = Value::from_bits(bits);
        }
        for b in 0..w {
            frame[s].set_bit(l + b, v.bit(b));
        }
    }
}

/// A finished procedure call, popped from the frame stack for copy-back:
/// the call marker's modes/classes/actual expressions plus the locals
/// frame that lived alongside it.
pub(crate) struct ProcCallDone {
    pub(crate) modes: Vec<hdl_ir::ArgMode>,
    pub(crate) classes: Vec<hdl_ir::FormalClass>,
    pub(crate) args: Vec<Expr>,
    pub(crate) locals: Vec<Value>,
}
