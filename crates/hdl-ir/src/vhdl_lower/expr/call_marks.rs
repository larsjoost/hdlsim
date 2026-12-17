//! Refined call-return type marks for record operators and field
//! selects over call results: the callee's overload set is filtered by
//! the actuals' type marks (LRM 12.5.2 feasibility) before the return
//! type is read, so a record-typed call result keeps its type through
//! the operators and selects that consume it.

use super::*;

impl<'a> Lower<'a> {
    /// The single feasible return record mark of a call whose overloads
    /// are first filtered by the actuals' type marks (LRM 12.5.2
    /// feasibility): `exp(z)` with `z : complex` is feasible only as the
    /// complex overload, so the return mark is `complex` even though the
    /// visible exp overloads also return `complex_polar` and `real` — an
    /// unfiltered read refuses the pick (several qualifying marks) and a
    /// record operator over the call result lowers as a native BinOp over
    /// packed record bits (garbage fields), or a field select of the
    /// result lowers to the unknown-value placeholder. `None` when no
    /// overload survives, the survivors' return marks disagree, or the
    /// winning mark is not a record type the field map knows.
    pub(super) fn refined_call_return_mark(
        &self,
        base: &str,
        arg_marks: &[String],
    ) -> Option<String> {
        let mut cands: Vec<&FuncIr> = Vec::new();
        if let Some((_, c)) = self.func_cands(base) {
            cands.extend(c.iter());
        }
        if let Some(c) = self.funcs_ce.get(base) {
            cands.extend(c.iter().map(|f| &**f));
        }
        // Feasibility (LRM 12.5.2): the positional argument count matches
        // and every known actual mark meets a formal whose mark is empty
        // or equal (type marks are case-insensitive). An unknown actual
        // mark accepts any formal, so an operand over call results stays
        // unrefined.
        cands.retain(|f| {
            f.args.len() == arg_marks.len()
                && f.args
                    .iter()
                    .zip(arg_marks.iter())
                    .all(|(a, m)| m.is_empty() || a.2.is_empty() || a.2.eq_ignore_ascii_case(m))
        });
        let mut ret: Option<&str> = None;
        for f in cands.iter() {
            let r = f.ret_ty.as_str();
            if r.is_empty() {
                continue;
            }
            match ret {
                Some(prev) if !prev.eq_ignore_ascii_case(r) => return None,
                _ => ret = Some(r),
            }
        }
        let m = ret?;
        self.rec_field_ty
            .keys()
            .any(|(r, _)| r.eq_ignore_ascii_case(m))
            .then(|| m.to_string())
    }

    /// The refined return record mark of a lowered call operand (the
    /// operator-side use of [`Self::refined_call_return_mark`]): the
    /// operand's own arguments' type marks filter the callee's overloads
    /// before the return mark is read. A lowered actual may carry no
    /// mark (a record aggregate lowers to a bare field Concat) — the
    /// argument's syntax node answers then: a qualified actual
    /// (`complex'(…)`), or the operand machinery's record mark of a
    /// name actual.
    pub(super) fn refined_call_operand_mark(
        &self,
        lowered: &Expr,
        call: &SyntaxNode,
    ) -> Option<String> {
        let Expr::Call { name, args, .. } = lowered else {
            return None;
        };
        // The resolved call key may carry a unit scope and a return-type
        // specialization suffix; the bare designator is what dispatch
        // pools on.
        let fname = name.rsplit('\u{1f}').next().unwrap_or(name);
        let fname = fname.split('#').next().unwrap_or(fname);
        let arg_nodes: Vec<SyntaxNode> = if call.kind() == SyntaxKind::Call {
            let kids = real_children(call);
            let callee_pos = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
            kids.iter()
                .enumerate()
                .filter(|(i, k)| Some(*i) != callee_pos && is_expr_node(k.kind()))
                .map(|(_, k)| k.clone())
                .collect()
        } else {
            Vec::new()
        };
        let arg_marks: Vec<String> = args
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let m = self.actual_type_mark(a);
                if !m.is_empty() {
                    return m;
                }
                match arg_nodes.get(i) {
                    Some(n) if n.kind() == SyntaxKind::Qualified => real_children(n)
                        .iter()
                        .find(|c| c.kind() == SyntaxKind::Name)
                        .map(|c| self.kw(c))
                        .unwrap_or_default(),
                    Some(n) => self.operand_record_type(n).unwrap_or_default(),
                    None => String::new(),
                }
            })
            .collect();
        self.refined_call_return_mark(fname, &arg_marks)
    }

    /// Debug trace for the overload mis-pick precondition (the #345/#351/
    /// #353 family): a lowered call whose actuals carry no type marks
    /// while its same-named pool holds overloads whose non-empty formal
    /// marks disagree — the runtime's width-only last resort cannot
    /// separate such families, so a wrong-family body can win.
    /// `--trace-overload` prints one line per site; zero rows over a
    /// design battery means no untyped multi-family dispatches are being
    /// emitted. This is a lowerer-side diagnostic by design (memory
    /// #737): the runtime fallback stays as-is.
    pub(super) fn trace_untyped_dispatch(
        &self,
        fname: &str,
        args: &[Expr],
        arg_nodes: &[Option<SyntaxNode>],
    ) {
        if !crate::debug::TRACE_OVERLOAD.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        // All-empty actual marks are the precondition; a qualified
        // aggregate or a name actual answers through its syntax when the
        // lowered form carries none (the #353 fallback).
        let untyped = args.iter().enumerate().all(|(i, a)| {
            if !self.actual_type_mark(a).is_empty() {
                return false;
            }
            match arg_nodes.get(i).and_then(|n| n.as_ref()) {
                Some(n) if n.kind() == SyntaxKind::Qualified => real_children(n)
                    .iter()
                    .find(|c| c.kind() == SyntaxKind::Name)
                    .map(|c| self.kw(c))
                    .unwrap_or_default()
                    .is_empty(),
                Some(n) => self.operand_record_type(n).unwrap_or_default().is_empty(),
                None => true,
            }
        });
        if !untyped {
            return;
        }
        let mut cands: Vec<&FuncIr> = Vec::new();
        if let Some((_, c)) = self.func_cands(fname) {
            cands.extend(c.iter());
        }
        if let Some(c) = self.funcs_ce.get(&fname.to_ascii_lowercase()) {
            cands.extend(c.iter().map(|f| &**f));
        }
        cands.retain(|f| !crate::ir::is_bodiless(&f.body) && f.args.len() == args.len());
        // Per position: the distinct non-empty formal marks across the
        // bodied candidates — two or more is a family split the width
        // model may not separate.
        let fams: Vec<Vec<String>> = (0..args.len())
            .map(|i| {
                let mut marks: Vec<String> = Vec::new();
                for f in &cands {
                    let m = f.args[i].2.clone();
                    if !m.is_empty() && !marks.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
                        marks.push(m);
                    }
                }
                marks
            })
            .collect();
        if !fams.iter().any(|f| f.len() >= 2) {
            return;
        }
        eprintln!(
            "overload-untyped name={fname} arity={} formal-families={fams:?}",
            args.len()
        );
    }
}
