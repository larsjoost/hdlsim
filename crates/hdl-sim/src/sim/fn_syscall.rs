//! Statement-level syscalls inside function bodies: the `FnRunner`
//! dispatch that can run under `&Simulator` (pure or pump-latched).
//! Split out of `sim/runners.rs` to keep both at their standards
//! baseline; child module of `sim` so it can read the kernel's private
//! fields, the same pattern as `sim/fixpoint.rs`.

use super::runners::FnRunner;
use hdl_ir::value::Value;
use hdl_ir::Expr;

impl<'a> FnRunner<'a> {
    /// Statement-position syscall in a function body. True = handled:
    /// class field writes / randomize run as calls (`&self`-capable),
    /// assert/report latch through the pump (`FnRunner` holds only
    /// `&Simulator`, so it cannot emit), and IEEE math_real `uniform`
    /// folds on the frame slots. False = not handled — the caller's
    /// match falls through to the unsupported default.
    pub(super) fn exec_syscall(&mut self, name: &str, args: &[Expr]) -> bool {
        if name.starts_with("$setf::") || name.starts_with("$randomize::") {
            self.sim
                .eval_call(std::ptr::null(), name, args, &[], Some(self.locals));
        } else if name == "assert" || name == "report" {
            self.sim
                .latch_fn_report(name, args, Some(self.locals), None);
        } else if name.eq_ignore_ascii_case("uniform") {
            self.exec_uniform(args);
        } else {
            return false;
        }
        true
    }

    /// An assert/report wrapped in a span (the common lowering): latch
    /// with the statement's own span. True = the spanned statement was a
    /// report/assert and has been fully handled.
    pub(super) fn exec_spanned_syscall(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Option<hdl_syntax::source::Span>,
    ) -> bool {
        if name != "assert" && name != "report" {
            return false;
        }
        self.sim
            .latch_fn_report(name, args, Some(self.locals), span);
        true
    }

    /// Execute `uniform(seed1, seed2, x)` against the frame: reads the
    /// seed slots, steps the combined LCG, writes the new seeds and the
    /// returned real back. A malformed call (wrong arity, non-slot args)
    /// is skipped — matching the "syscall dropped" behavior of other
    /// unrunnable calls rather than corrupting the frame.
    fn exec_uniform(&mut self, args: &[Expr]) {
        let Some((s1_slot, s2_slot, x_slot)) =
            crate::sim::value_util::uniform_slots(args, self.locals.len())
        else {
            return;
        };
        let s1 = self.locals[s1_slot].to_u64().unwrap_or(1) as i64;
        let s2 = self.locals[s2_slot].to_u64().unwrap_or(1) as i64;
        let (s1, s2, x) = crate::sim::value_util::uniform_step(s1, s2);
        let w1 = self.locals[s1_slot].width().max(1);
        let w2 = self.locals[s2_slot].width().max(1);
        self.locals[s1_slot] = Value::from_u64(w1, s1.max(0) as u64);
        self.locals[s2_slot] = Value::from_u64(w2, s2.max(0) as u64);
        self.locals[x_slot] = Value::from_f64(x);
    }
}
