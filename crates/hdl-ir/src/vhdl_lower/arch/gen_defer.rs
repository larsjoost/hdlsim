//! Deferred for-generate lowering: a `for i in p'range generate` whose
//! range hangs on an unconstrained port is sized by the actual only at
//! elaboration, so it lowers to a runtime loop in an implicit process.

use super::*;

impl<'a> Lower<'a> {
    /// Whether any range expression between `in` and `generate` names an
    /// unconstrained port (a port whose bounds the connected actual supplies
    /// at elaboration, LRM 5.3).
    pub(super) fn range_refs_uncon_port(
        &self,
        kids: &[SyntaxNode],
        in_pos: usize,
        gen_pos: usize,
    ) -> bool {
        let base_names = |k: &SyntaxNode| -> Vec<String> {
            match k.kind() {
                SyntaxKind::Attr => real_children(k)
                    .iter()
                    .filter(|c| c.kind() == SyntaxKind::Name)
                    .map(|c| self.text(c))
                    .collect(),
                SyntaxKind::Range => real_children(k)
                    .iter()
                    .filter(|c| matches!(c.kind(), SyntaxKind::Attr | SyntaxKind::Name))
                    .flat_map(|c| {
                        if c.kind() == SyntaxKind::Attr {
                            real_children(c)
                                .iter()
                                .filter(|n| n.kind() == SyntaxKind::Name)
                                .map(|n| self.text(n))
                                .collect()
                        } else {
                            vec![self.text(c)]
                        }
                    })
                    .collect(),
                SyntaxKind::Name => vec![self.text(k)],
                _ => Vec::new(),
            }
        };
        kids.iter()
            .enumerate()
            .filter(|(i, _)| *i > in_pos && *i < gen_pos)
            .any(|(_, k)| {
                base_names(k).iter().any(|n| {
                    self.object_id(n)
                        .is_some_and(|id| self.uncon_ports.contains(&id))
                })
            })
    }

    /// Lower a for-generate whose range is an unconstrained port's attribute
    /// (`for i in din'range generate`): the bounds are only known once the
    /// port is connected to its actual, so a body of concurrent signal
    /// assignments (syntactically sequential-compatible) becomes a runtime
    /// `for` loop inside an implicit `process(all)`. Returns false when the
    /// body holds anything else — the caller then keeps the plain skip.
    pub(super) fn lower_deferred_gen_for(
        &mut self,
        module: &mut ModuleIr,
        s: &SyntaxNode,
        proc_idx: &mut usize,
    ) -> bool {
        let kids = real_children(s);
        let (var, gen_pos, in_pos, _) = self.gen_for_vars(&kids);
        if !self.range_refs_uncon_port(&kids, in_pos, gen_pos) {
            return false;
        }
        let Some(var) = var else { return false };
        let (decls, body) = self.gen_body(&kids[gen_pos + 1..]);
        if !decls.is_empty() {
            return false;
        }
        let var_id = self.fresh_for_var(&var);
        let outer = self.names.insert(var.clone(), var_id);
        let stmts = self.deferred_gen_body(&body, *proc_idx);
        match outer {
            Some(id) => {
                self.names.insert(var.clone(), id);
            }
            None => {
                self.names.remove(&var);
            }
        }
        let Some(stmts) = stmts else { return false };
        let range_node = kids
            .iter()
            .enumerate()
            .find(|(i, k)| *i > in_pos && *i < gen_pos && is_expr_node(k.kind()))
            .map(|(_, k)| k);
        let (lo, hi, downto) = self.for_range_bounds(range_node);
        let for_stmt = self.make_for(var_id, lo, hi, downto, Stmt::Block(stmts));
        module.processes.push(ProcessIr {
            kind: ProcKind::Always,
            sens: Sens::All,
            body: for_stmt,
            label: self.gen_label(s, Some(&var)),
            origin: "for-generate over an unconstrained port range".to_string(),
            gen_scope: self.gen_path.join("."),
            initial: true,
        });
        *proc_idx += 1;
        true
    }

    /// Lower a deferred generate's body: concurrent signal assignments
    /// become sequential signal assignments inside the runtime loop.
    /// `None` when the body holds anything else.
    fn deferred_gen_body(&mut self, body: &[SyntaxNode], proc_idx: usize) -> Option<Vec<Stmt>> {
        let mut stmts: Vec<Stmt> = Vec::new();
        for k in body {
            if matches!(k.kind(), SyntaxKind::NullStmt | SyntaxKind::Punct) {
                continue;
            }
            if k.kind() != SyntaxKind::ConcAssign {
                return None;
            }
            match self.lower_conc_assign(k, proc_idx) {
                Some(ConcOut::Assign(a)) => stmts.push(Stmt::Assign {
                    lhs: a.lhs,
                    rhs: a.rhs,
                    nba: true,
                }),
                Some(ConcOut::Assigns(as_)) => {
                    stmts.extend(as_.into_iter().map(|a| Stmt::Assign {
                        lhs: a.lhs,
                        rhs: a.rhs,
                        nba: true,
                    }))
                }
                _ => return None,
            }
        }
        if stmts.is_empty() {
            None
        } else {
            Some(stmts)
        }
    }
}
