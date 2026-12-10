//! Expression width estimation (`expr_width_est`) and its clamp warning:
//! the estimate feeds unconstrained return widths and waveform splits, so
//! it is capped at [`MAX_EST_WIDTH`] (never `usize::MAX` — that would abort
//! at the `Value` allocation or overflow downstream arithmetic) and callers
//! warn when the cap is hit. Split out of `width.rs` to keep it under the
//! module-size baseline.

use super::*;

/// Cap for width estimates: a concat/slice/replicate wider than this is not
/// representable sanely (a `Value` of this width is already ~2 MB), and
/// clamping here also keeps downstream estimate arithmetic (`offset + tw`
/// in the waveform split) from overflowing. Callers that turn an estimate
/// into a real width warn via [`Lower::est_width_warn`].
pub(super) const MAX_EST_WIDTH: usize = 1 << 24;

impl<'a> Lower<'a> {
    /// Estimated bit width of a lowered expression (lowerer-side; used to give
    /// unconstrained return types the width of what is actually returned).
    pub(super) fn expr_width_est(&self, e: &Expr) -> usize {
        match e {
            Expr::Lit(v) => v.width(),
            Expr::Real(_) => 64,
            Expr::Sig(s) => {
                if self.sig_dynw.contains_key(s) {
                    // A dynamic-width subprogram local's registration width
                    // is a fallback, not a bound: the unconstrained-return
                    // fixup must keep the historical 32-slot convention
                    // (the real width is per-call, `FuncIr.dyn_locals`).
                    32
                } else {
                    self.sig_width.get(s).copied().unwrap_or(32).max(1)
                }
            }
            Expr::Bin { l, r, .. } => self.expr_width_est(l).max(self.expr_width_est(r)),
            Expr::Un { e, .. } => self.expr_width_est(e),
            Expr::Cond { t, e, .. } => self.expr_width_est(t).max(self.expr_width_est(e)),
            Expr::Concat(parts) => parts
                .iter()
                .map(|p| self.expr_width_est(p))
                // Clamped at MAX_EST_WIDTH: a wider estimate used to overflow
                // here in debug (panicking the whole group compile) and wrap
                // silently in release.
                .fold(0usize, |a, b| a.saturating_add(b))
                .clamp(1, MAX_EST_WIDTH),
            Expr::Sel { msb, lsb, .. } => {
                let a = self.ce(msb).and_then(|v| v.to_u64()).unwrap_or(0) as usize;
                let b = self.ce(lsb).and_then(|v| v.to_u64()).unwrap_or(0) as usize;
                a.abs_diff(b).saturating_add(1).min(MAX_EST_WIDTH)
            }
            Expr::Idx { e, .. } => self.expr_width_est(e),
            Expr::Call { name, args, .. } => self
                .funcs
                .get(&name.to_ascii_lowercase())
                .and_then(|c| {
                    // Overloads: prefer the candidate with this call's
                    // formal count (ret_width only depends on the body).
                    c.iter()
                        .find(|f| f.args.len() == args.len())
                        .or_else(|| c.first())
                })
                .map(|f| f.ret_width)
                .unwrap_or(32)
                .max(1),
            Expr::Replicate { count, e } => (self.ce(count).and_then(|v| v.to_u64()).unwrap_or(1)
                as usize)
                .saturating_mul(self.expr_width_est(e))
                .min(MAX_EST_WIDTH),
            Expr::Resize { width, .. } => *width,
            Expr::Signed(e) => self.expr_width_est(e),
            Expr::ToString { .. } => 8 * 12,
            _ => 32,
        }
    }

    /// [`Self::expr_width_est`] for callers that turn the estimate into a
    /// real width: emits a spanned warning when the estimate hits the cap,
    /// so an absurdly wide expression is visible instead of silently
    /// clamped (a plain `usize::MAX` clamp would abort later at the `Value`
    /// allocation or overflow downstream arithmetic).
    pub(super) fn est_width_warn(&mut self, e: &Expr, span: Option<Span>) -> usize {
        let w = self.expr_width_est(e);
        if w >= MAX_EST_WIDTH {
            if let Some(span) = span {
                self.warn(
                    span,
                    format!("expression width estimate clamps at {MAX_EST_WIDTH} bits"),
                );
            }
        }
        w
    }
}
