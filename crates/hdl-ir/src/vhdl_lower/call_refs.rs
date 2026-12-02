//! Design-call reference detection: whether an expression calls a
//! subprogram the kernel can evaluate at runtime. Split out of `width.rs`
//! (which hosts the sibling `refs_impure_call` walk) to keep every module
//! at its standards baseline.

use std::collections::HashSet;

use super::*;

/// Walk state for [`Lower::refs_misexecuted_calls`]: `on_path` holds the
/// names on the current call path (re-entry = recursion); `settled` holds
/// names fully walked with no finding, so diamond call graphs don't read
/// as cycles.
#[derive(Default)]
struct CallWalk {
    on_path: HashSet<String>,
    settled: HashSet<String>,
}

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

    /// Whether `ex` reaches a subprogram call chain the kernel would
    /// misexecute when evaluating the initializer's runtime slot:
    /// - a body containing a suspension statement (`wait`, `wait until`,
    ///   `#delay`) — bodies run inline, so the kernel would skip the
    ///   suspension and the constant would change value mid-simulation,
    ///   silently;
    /// - a body re-entered on the current call path (recursion) — the
    ///   const-eval depth guard aborts such chains, and the runtime's own
    ///   guard truncates them to a silent wrong value.
    ///
    /// Either way the initializer keeps the X binding — and, for pure
    /// calls, the W0401 warning. Bounded deep recursion that the
    /// const-eval aborts but the runtime would complete also lands here
    /// (conservative: a loud false warning beats a silent wrong value).
    pub(in crate::vhdl_lower) fn refs_misexecuted_calls(&self, ex: &Expr) -> bool {
        self.expr_misexecutes(ex, &mut CallWalk::default())
    }

    fn expr_misexecutes(&self, ex: &Expr, w: &mut CallWalk) -> bool {
        match ex {
            Expr::Call { name, args, .. } => {
                self.call_misexecutes(name, w) || args.iter().any(|a| self.expr_misexecutes(a, w))
            }
            Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } => false,
            Expr::Bin { l, r, .. } => self.expr_misexecutes(l, w) || self.expr_misexecutes(r, w),
            Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
                self.expr_misexecutes(e, w)
            }
            Expr::Cond { c, t, e } => {
                self.expr_misexecutes(c, w)
                    || self.expr_misexecutes(t, w)
                    || self.expr_misexecutes(e, w)
            }
            Expr::Concat(v) => v.iter().any(|e| self.expr_misexecutes(e, w)),
            Expr::Stream { e, .. } => self.expr_misexecutes(e, w),
            Expr::Replicate { count, e } => {
                self.expr_misexecutes(count, w) || self.expr_misexecutes(e, w)
            }
            Expr::Sel { e, msb, lsb } => {
                self.expr_misexecutes(e, w)
                    || self.expr_misexecutes(msb, w)
                    || self.expr_misexecutes(lsb, w)
            }
            Expr::Idx { e, i } => self.expr_misexecutes(e, w) || self.expr_misexecutes(i, w),
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
                self.expr_misexecutes(e, w)
            }
        }
    }

    /// Whether any registered overload of `name` (a real body, not a
    /// forward-reference stub) misexecutes, directly or through nested
    /// calls. Re-entering a name on the current call path IS a finding
    /// (recursion); `settled` memoizes names fully walked without one so
    /// diamond-shaped call graphs don't read as cycles.
    fn call_misexecutes(&self, name: &str, w: &mut CallWalk) -> bool {
        let key = name.to_ascii_lowercase();
        if !w.on_path.insert(key.clone()) {
            return true;
        }
        let found = self
            .funcs
            .get(&key)
            .is_some_and(|c| c.iter().any(|f| self.stmt_misexecutes(&f.body, w)))
            || self
                .funcs_ce
                .get(&key)
                .is_some_and(|c| c.iter().any(|f| self.stmt_misexecutes(&f.body, w)));
        w.on_path.remove(&key);
        if found {
            true
        } else {
            w.settled.insert(key);
            false
        }
    }

    /// Whether a statement-position SysCall misexecutes on its own — a
    /// user procedure dispatches to [`Self::call_misexecutes`]; a `report`
    /// or `assert` with a failing severity means the initializer would
    /// fail elaboration (LRM 1076 §10.8: error/failure aborts it; `assert`
    /// defaults to error, `report` to note). Severity arguments are
    /// decoded only when literal; anything else is conservatively treated
    /// as failing (the ce evaluates dynamic severities itself, so a
    /// folded-benign case never reaches this walk).
    fn syscall_misexecutes(&self, name: &str, args: &[Expr], w: &mut CallWalk) -> bool {
        match name {
            "report" => lit_severity(args, 1).is_none_or(|s| s == "error" || s == "failure"),
            "assert" => lit_severity(args, 2)
                .map(|s| s == "error" || s == "failure")
                .unwrap_or(true),
            _ => self.call_misexecutes(name, w),
        }
    }

    fn stmt_misexecutes(&self, s: &Stmt, w: &mut CallWalk) -> bool {
        match s {
            Stmt::Wait { .. } | Stmt::WaitUntil { .. } | Stmt::Delay { .. } => true,
            Stmt::Block(ss) => ss.iter().any(|s| self.stmt_misexecutes(s, w)),
            Stmt::If { cond, then, els } => {
                self.expr_misexecutes(cond, w)
                    || self.stmt_misexecutes(then, w)
                    || els.as_deref().is_some_and(|e| self.stmt_misexecutes(e, w))
            }
            Stmt::Case { items, default, .. } => {
                items.iter().any(|(_, s)| self.stmt_misexecutes(s, w))
                    || default
                        .as_deref()
                        .is_some_and(|d| self.stmt_misexecutes(d, w))
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                self.stmt_misexecutes(init, w)
                    || self.expr_misexecutes(cond, w)
                    || self.stmt_misexecutes(step, w)
                    || self.stmt_misexecutes(body, w)
            }
            Stmt::Repeat { count, body } => {
                self.expr_misexecutes(count, w) || self.stmt_misexecutes(body, w)
            }
            Stmt::SysCall { name, args, .. } => {
                self.syscall_misexecutes(name, args, w)
                    || args.iter().any(|a| self.expr_misexecutes(a, w))
            }
            Stmt::Assign { lhs, rhs, .. }
            | Stmt::AssignDelayed { lhs, rhs, .. }
            | Stmt::ProcContAssign { lhs, rhs } => {
                self.expr_misexecutes(lhs, w) || self.expr_misexecutes(rhs, w)
            }
            Stmt::ExprStmt(e) => self.expr_misexecutes(e, w),
            Stmt::Return(e) => self.expr_misexecutes(e, w),
            Stmt::Deassign { lhs } => self.expr_misexecutes(lhs, w),
            Stmt::Spanned { inner, .. } => self.stmt_misexecutes(inner, w),
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Null => false,
        }
    }
}

/// Literal severity string of a `report`/`assert` SysCall argument
/// (`args[i]`): lowercase, or `None` when absent or not a literal. Decodes
/// the bit-packed string exactly like `ce_severity` does.
fn lit_severity(args: &[Expr], i: usize) -> Option<String> {
    match args.get(i) {
        Some(Expr::Lit(v)) => Some(
            v.bits()
                .chunks(8)
                .rev()
                .filter_map(|c| {
                    let mut b = 0u8;
                    for (j, &bit) in c.iter().enumerate() {
                        if bit == crate::value::V1 {
                            b |= 1 << j;
                        }
                    }
                    (b != 0).then_some(b as char)
                })
                .collect::<String>()
                .to_ascii_lowercase(),
        ),
        _ => None,
    }
}
