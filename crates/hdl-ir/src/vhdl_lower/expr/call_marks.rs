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
}
