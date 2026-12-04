//! Defer-to-runtime binding for unfoldable constants: `const_bind_runtime`
//! registers the module-level runtime slot (a plain-named signal) plus the
//! t=0 init assignment when a constant's initializer holds a design call —
//! LRM 1076 §4.3.2 elaboration semantics. Split out of
//! `decls/constant.rs` to keep every function at its standards baseline;
//! child of `decls`, same visibility as the other `Lower` impl blocks.

use super::constant::ConstDeclParse;
use super::*;

impl<'a> Lower<'a> {
    /// Defer-to-runtime binding of an unfoldable constant whose
    /// initializer contains a design-function call (LRM 1076 §4.3.2 —
    /// elaboration evaluates it): a plain-named module signal (the
    /// runtime slot, registered like a signal declaration) plus a t=0
    /// assignment the kernel evaluates at simulation start. Uses resolve
    /// through the signal namespace, so element/field reads behave like
    /// any array/record object. Returns false — keeping the X binding —
    /// when the initializer holds no callable body.
    pub(in crate::vhdl_lower) fn const_bind_runtime(
        &mut self,
        module: &mut ModuleIr,
        ex: &Expr,
        p: &ConstDeclParse,
        d: &SyntaxNode,
    ) -> bool {
        // A constant whose initializer only reads already-deferred
        // runtime-slot constants (no design call of its own) defers too:
        // the lowerer cannot fold it (the slot has no value yet), and the
        // t=0 init process assigns slots in declaration order, so the
        // later assign reads the settled value.
        let mut slots = false;
        let mut signal = false;
        self.classify_sig_reads(ex, &mut slots, &mut signal);
        if !self.refs_design_call(ex) && !(slots && !signal) {
            return false;
        }
        // A call chain the kernel would misexecute — a suspension body
        // (`wait` inside an inline-run body: the constant would change
        // value mid-simulation, silently) — cannot back a runtime slot:
        // keep the X binding, and the W0401 warning for pure calls.
        // Recursion and failing report/assert stay deferrable: the
        // runtime's depth guard latches recursion and stops the run with
        // the call chain, and an error/failure assert replays at t=0
        // exactly as the LRM reports an elaboration failure — both loud.
        if self.refs_misexecuted_calls(ex) {
            return false;
        }
        // An initializer hanging on an unbound formal generic is constant
        // per instance: the bare module has no value to slot, and the
        // bare-context fold failure must stay silent (const_bind_unfolded
        // records the per-instance property).
        if p.init
            .as_ref()
            .is_some_and(|init| self.refs_unset_generic(init))
        {
            return false;
        }
        let span = d.span();
        for n in &p.names {
            // All-or-nothing: a taken name keeps the whole declaration on
            // the X path (a partial binding would split its uses).
            if self.names.contains_key(n) || self.names.keys().any(|k| k.eq_ignore_ascii_case(n)) {
                return false;
            }
        }
        for n in &p.names {
            match self.register_runtime_const_slot(
                module,
                n,
                p.type_mark.as_ref(),
                p.constraint.as_ref(),
                span,
            ) {
                Some(id) => {
                    self.pending_runtime_const_inits.push((id, ex.clone()));
                    self.runtime_const_slots.insert(id);
                    // The dump is the elaboration-time view: the slot's real
                    // width is known even though its value is not, so the
                    // placeholder carries the slot width, not 1.
                    let w = module.signals[id as usize].width.max(1);
                    self.dump_const(n, "constant", d.span(), "runtime", &Value::x(w));
                }
                // Unreachable after the taken-name pre-check above (same
                // test); bailing keeps the X binding for any remainder.
                None => return false,
            }
        }
        true
    }
}
