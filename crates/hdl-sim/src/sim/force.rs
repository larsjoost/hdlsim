//! Verilog `force`/`release` system tasks (IEEE 1364 §11.5/10.4): `force`
//! overrides every driver of the target until `release`, which removes the
//! force — the value then holds until the next ordinary assignment.

use super::Simulator;
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::Value;
use hdl_ir::Expr;

impl Simulator {
    /// `force lhs = rhs;` / `release lhs;` — whole-signal targets only;
    /// slices are not modeled.
    pub(super) fn sys_force_release(
        &mut self,
        name: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) {
        let Some(Expr::Sig(s)) = args.first() else {
            return;
        };
        let sig = *s as FlatSigId;
        match name {
            "force" if args.len() == 2 => {
                let v = self.eval_expr(&args[1], locals);
                if let Some(f) = self.forced.get_mut(sig as usize) {
                    *f = Some(v.clone());
                }
                self.set_sig_force(sig, v);
            }
            "release" => {
                if let Some(f) = self.forced.get_mut(sig as usize) {
                    *f = None;
                }
            }
            _ => {}
        }
    }
}
