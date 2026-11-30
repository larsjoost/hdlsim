//! Design-call reference detection: whether an expression calls a
//! subprogram the kernel can evaluate at runtime. Split out of `width.rs`
//! (which hosts the sibling `refs_impure_call` walk) to keep every module
//! at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Whether `ex` contains a call to a design function the kernel can
    /// evaluate at runtime (a registered subprogram with a body — stubs
    /// from forward references don't count). Runtime-slot constant
    /// initializers are deferred to a t=0 process only when this holds;
    /// otherwise the value could never appear and the X binding stays.
    pub(in crate::vhdl_lower) fn refs_design_call(&self, ex: &Expr) -> bool {
        match ex {
            Expr::Call { name, args, .. } => {
                self.has_function_body(name) || args.iter().any(|a| self.refs_design_call(a))
            }
            Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } => false,
            Expr::Bin { l, r, .. } => self.refs_design_call(l) || self.refs_design_call(r),
            Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
                self.refs_design_call(e)
            }
            Expr::Cond { c, t, e } => {
                self.refs_design_call(c) || self.refs_design_call(t) || self.refs_design_call(e)
            }
            Expr::Concat(v) => v.iter().any(|e| self.refs_design_call(e)),
            Expr::Stream { e, .. } => self.refs_design_call(e),
            Expr::Replicate { count, e } => {
                self.refs_design_call(count) || self.refs_design_call(e)
            }
            Expr::Sel { e, msb, lsb } => {
                self.refs_design_call(e) || self.refs_design_call(msb) || self.refs_design_call(lsb)
            }
            Expr::Idx { e, i } => self.refs_design_call(e) || self.refs_design_call(i),
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
                self.refs_design_call(e)
            }
        }
    }

    /// Whether any registered overload of `name` carries a body.
    fn has_function_body(&self, name: &str) -> bool {
        self.funcs
            .get(&name.to_ascii_lowercase())
            .map(|cands| cands.iter().any(|f| !crate::ir::is_bodiless(&f.body)))
            .unwrap_or(false)
    }
}
