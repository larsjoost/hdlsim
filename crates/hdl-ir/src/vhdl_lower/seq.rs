//! Sequential-statement lowering: if/case/loops/waits, protected-type LHS helpers, and flat-slot loop ranges.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

use super::*;

mod assert;

impl<'a> Lower<'a> {
    /// Lower a run of sequential statements into a Block.
    pub(super) fn lower_seq_block(&mut self, n: &SyntaxNode) -> Stmt {
        let stmts: Vec<Stmt> = real_children(n)
            .iter()
            .filter(|k| is_stmt_node(k.kind()))
            .map(|k| self.lower_seq_stmt(k))
            .collect();
        if stmts.len() == 1 {
            hdl_syntax::expect_invariant!(stmts.into_iter().next(), "checked stmts.len() == 1")
        } else {
            Stmt::Block(stmts)
        }
    }

    /// Lower one sequential statement, wrapped in `Stmt::Spanned` (drives
    /// line/branch coverage).
    pub(super) fn lower_seq_stmt(&mut self, s: &SyntaxNode) -> Stmt {
        let span = s.span();
        let inner = self.lower_seq_stmt_impl(s);
        Stmt::Spanned {
            span,
            inner: Box::new(inner),
        }
    }

    /// If `l` is a bare state-variable name of the protected body being
    /// lowered (not shadowed), return (type, field, lsb, width) so the
    /// assignment becomes a `$setf` write.
    pub(super) fn prot_field_lhs(&self, l: &SyntaxNode) -> Option<(String, String, usize, usize)> {
        if l.kind() != SyntaxKind::Name {
            return None;
        }
        let key = self.kw(l).to_ascii_lowercase();
        if self.sig_id(&key).is_some() {
            return None; // local/param shadows the field
        }
        let t = self.prot_body_ctx.as_ref()?;
        let pt = self.prot_types.get(t)?;
        let f = pt.fields.iter().find(|(n, _, _, _)| *n == key);
        let (_, w, lsb, _) = f?;
        Some((t.clone(), key, *lsb, *w))
    }

    /// Target rooted at a protected state variable but not a whole field
    /// (`st.ptr := …`): cannot use `$setf` — dropped (placeholder).
    pub(super) fn prot_nested_lhs(&self, l: &SyntaxNode) -> bool {
        let text = match l.kind() {
            SyntaxKind::Name => self.kw(l),
            SyntaxKind::Call => real_children(l)
                .iter()
                .find(|c| c.kind() == SyntaxKind::Name)
                .map(|c| self.kw(c))
                .unwrap_or_default(),
            _ => return false,
        };
        let base = text.split('.').next().unwrap_or("").to_ascii_lowercase();
        if base.is_empty() || self.sig_id(&base).is_some() {
            return false; // local/param shadows the field
        }
        let Some(t) = self.prot_body_ctx.as_ref() else {
            return false;
        };
        let Some(pt) = self.prot_types.get(t) else {
            return false;
        };
        pt.fields.iter().any(|(n, _, _, _)| *n == base)
    }

    /// Conditional waveform tail shared by signal and variable assignment
    /// (`x := a when c else b;`).
    fn lower_cond_assign(
        &mut self,
        tail: &[SyntaxNode],
        l: &SyntaxNode,
        nba: bool,
    ) -> Option<Stmt> {
        self.lower_cond_waveform(tail, &self.consts.clone())
            .map(|e| Stmt::Assign {
                lhs: self.lower_expr(l, &self.consts.clone()),
                rhs: e,
                nba,
            })
    }

    /// Scalar assignment tail shared by signal (`<=`) and variable (`:=`):
    /// protected field LHS -> `$setf`, nested protected LHS -> skip,
    /// otherwise a plain assignment.
    fn finish_scalar_assign(&mut self, l: &SyntaxNode, r: &SyntaxNode, nba: bool) -> Stmt {
        if let Some((t, f, lsb, w)) = self.prot_field_lhs(l) {
            let rv = self.lower_rhs(l, r, &self.consts.clone());
            return Stmt::SysCall {
                name: format!("$setf::{}::{}@{},{}", t, f, lsb, w),
                args: vec![
                    Expr::Call {
                        name: "$this".into(),
                        args: vec![],
                        shapes: Vec::new(),
                    },
                    rv,
                ],
                shapes: Vec::new(),
            };
        }
        if self.prot_nested_lhs(l) {
            return Stmt::Null;
        }
        Stmt::Assign {
            lhs: self.lower_expr(l, &self.consts.clone()),
            rhs: self.lower_rhs(l, r, &self.consts.clone()),
            nba,
        }
    }

    /// Lower `s <= ...;`: delayed waveform, conditional waveform, or plain
    /// delta-delayed assignment. A parenthesized target list is not lowered.
    fn lower_seq_assign(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        // `(a, b) := f(...);` — parenthesized target list: not
        // lowered (no error).
        if kids.first().is_some_and(|k| k.kind() == SyntaxKind::Punct) {
            return Stmt::Null;
        }
        let lhs = kids.iter().find(|k| {
            matches!(
                k.kind(),
                SyntaxKind::Name | SyntaxKind::Call | SyntaxKind::PartSelect
            )
        });
        let op_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "<");
        let has_when = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "when");
        let has_after = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "after");
        if has_after {
            return self.lower_waveform_assign(&kids, lhs, op_pos);
        }
        if has_when {
            if let (Some(l), Some(op)) = (lhs, op_pos) {
                if let Some(a) = self.lower_cond_assign(&kids[op + 2..], l, true) {
                    return a;
                }
            }
            return Stmt::Null;
        }
        let rhs = kids.iter().rev().find(|k| is_expr_node(k.kind()));
        match (lhs, rhs) {
            // VHDL signal assignment is delta-delayed
            (Some(l), Some(r)) => self.finish_scalar_assign(l, r, true),
            _ => Stmt::Null,
        }
    }

    /// Lower `s <= v [after t], ...`: each element schedules a transaction
    /// at now + its own delay; the process is not suspended.
    fn lower_waveform_assign(
        &mut self,
        kids: &[SyntaxNode],
        lhs: Option<&SyntaxNode>,
        op_pos: Option<usize>,
    ) -> Stmt {
        if let (Some(l), Some(op)) = (lhs, op_pos) {
            // `unaffected` elements schedule no transaction.
            let elems: Vec<WaveElem> = self
                .waveform_elems(kids, op + 1)
                .into_iter()
                .filter(|e| !self.is_unaffected_val(&e.val))
                .collect();
            if !elems.is_empty() {
                let lhs_e = self.lower_expr(l, &self.consts.clone());
                let mut stmts = Vec::new();
                for e in &elems {
                    // The delay may be a runtime expression (evaluated at
                    // statement execution).
                    let delay = e
                        .delay
                        .as_ref()
                        .map(|d| self.lower_expr(d, &self.consts.clone()));
                    let val = self.lower_rhs(l, &e.val, &self.consts.clone());
                    let a = match &delay {
                        None => Stmt::Assign {
                            lhs: lhs_e.clone(),
                            rhs: val,
                            nba: true,
                        },
                        Some(dv) => Stmt::AssignDelayed {
                            lhs: lhs_e.clone(),
                            rhs: val,
                            delay: dv.clone(),
                            transport: e.transport || elems.len() > 1,
                        },
                    };
                    stmts.push(match &e.cond {
                        Some(c) => Stmt::If {
                            cond: self.lower_expr(c, &self.consts.clone()),
                            then: Box::new(a),
                            els: None,
                        },
                        None => a,
                    });
                }
                return if stmts.len() == 1 {
                    hdl_syntax::expect_invariant!(stmts.pop(), "checked stmts.len() == 1")
                } else {
                    Stmt::Block(stmts)
                };
            }
        }
        Stmt::Null
    }

    /// Lower `v := ...;` (blocking): conditional expression or plain.
    fn lower_var_assign(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        let lhs = kids.iter().find(|k| {
            k.kind() == SyntaxKind::Name
                || k.kind() == SyntaxKind::Call
                || k.kind() == SyntaxKind::PartSelect
        });
        // Conditional expression: `v := a when c else b;`
        let has_when = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "when");
        if has_when {
            let colon_pos = kids
                .iter()
                .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
            if let (Some(l), Some(cp)) = (lhs, colon_pos) {
                if let Some(a) = self.lower_cond_assign(&kids[cp + 2..], l, false) {
                    return a;
                }
            }
            return Stmt::Null;
        }
        let rhs = kids.iter().rev().find(|k| is_expr_node(k.kind()));
        match (lhs, rhs) {
            (Some(l), Some(r)) => self.finish_scalar_assign(l, r, false),
            _ => Stmt::Null,
        }
    }

    pub(super) fn lower_seq_stmt_impl(&mut self, s: &SyntaxNode) -> Stmt {
        match s.kind() {
            SyntaxKind::SeqAssign => self.lower_seq_assign(s),
            SyntaxKind::VarAssign => self.lower_var_assign(s),
            SyntaxKind::If => self.lower_if(s),
            SyntaxKind::Case => self.lower_case(s),
            SyntaxKind::For => self.lower_for(s),
            SyntaxKind::LoopStmt => self.lower_loop(s),
            SyntaxKind::Wait => self.lower_wait(s),
            // Sequential block statement: lower its body statements as a
            // block (block-local declarations are not simulated).
            SyntaxKind::Block => self.lower_block_stmt(s),
            SyntaxKind::NullStmt => Stmt::Null,
            SyntaxKind::AssertStmt => self.lower_assert_stmt(s),
            SyntaxKind::ExitStmt => self.lower_exit_stmt(s),
            SyntaxKind::ReturnStmt => self.lower_return_stmt(s),
            SyntaxKind::CallStmt => self.lower_call_stmt(s),
            _ => Stmt::Null,
        }
    }

    /// Lower a block statement: its body as a block (local decls are not
    /// simulated).
    fn lower_block_stmt(&mut self, s: &SyntaxNode) -> Stmt {
        let stmts: Vec<Stmt> = real_children(s)
            .iter()
            .filter(|k| !is_decl_kind(k.kind()))
            .filter(|k| !matches!(k.kind(), SyntaxKind::Ident | SyntaxKind::Punct))
            .map(|k| self.lower_seq_stmt(k))
            .collect();
        Stmt::Block(stmts)
    }

    /// Lower an `exit`/`next` statement. The parser folds both into one
    /// ExitStmt node: the first ident child is the keyword. `exit` ends the
    /// loop (break), `next` skips to the loop step (continue) — LRM 1076
    /// §10.11/§10.12. Both take an optional `when cond;`.
    fn lower_exit_stmt(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        let mut idents = kids.iter().filter(|k| k.kind() == SyntaxKind::Ident);
        let is_next = idents
            .next()
            .map(|k| self.kw(k).eq_ignore_ascii_case("next"))
            .unwrap_or(false);
        // The loop label is the first identifier that is not a keyword of
        // the statement (`exit`/`next`/`when`); the stack stores lowercase.
        let label = idents.find_map(|k| match self.kw(k).as_str() {
            "exit" | "next" | "when" => None,
            other => Some(other.to_string()),
        });
        // Loops to unwind: 1 is the innermost; a labeled jump counts from
        // the exit site up to the named loop (illegal label: diagnose,
        // keep innermost).
        let depth = match label.as_deref() {
            None => 1,
            Some(l) => match self
                .loop_labels
                .iter()
                .rposition(|e| e.as_deref() == Some(l))
            {
                Some(i) => (self.loop_labels.len() - i) as u32,
                None => {
                    self.err(
                        s.span(),
                        format!("exit/next label '{l}' does not name an enclosing loop"),
                    );
                    1
                }
            },
        };
        let jump = if is_next {
            Stmt::Continue { depth }
        } else {
            Stmt::Break { depth }
        };
        let cond = kids
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|k| self.lower_expr(k, &self.consts.clone()));
        match cond {
            Some(c) => Stmt::If {
                cond: c,
                then: Box::new(jump),
                els: None,
            },
            None => jump,
        }
    }

    /// Lower a return statement; a bare `return;` returns a zero-width
    /// placeholder value.
    fn lower_return_stmt(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        let e = kids.iter().find(|k| is_expr_node(k.kind()));
        // A string-returning function's `RETURN "0"` (or any alphabet
        // literal) is text — lower the return expression in the string
        // context. `string'(...)` qualifiers set their own context.
        let saved = self.str_ctx;
        if self.fn_ret_str {
            self.str_ctx = true;
        }
        let ex = e
            .map(|e| self.lower_expr(e, &self.consts.clone()))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 0)));
        self.str_ctx = saved;
        Stmt::Return(Box::new(ex))
    }

    /// Lower a procedure call statement `foo(a, b);` (or bare `foo;`):
    /// Textio builtins get a `$textio_` prefix, protected-type method calls
    /// dispatch to `$callmethod`, and `std.env.finish` lowers to
    /// `$env_finish` so the kernel can capture the STATUS argument;
    /// Verilog `$finish(n)` keeps the plain "finish" name (its argument is
    /// a diagnostic level, not an exit status). A user-defined procedure
    /// that happens to be named `finish` is treated the same way — the
    /// simulation still stops, just without a status.
    fn lower_call_stmt(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        // `foo(a, b);` parses as CallStmt(Call(Name foo, (, args…)));
        // `foo;` as CallStmt(Name foo). Unwrap the Call so the callee
        // and the real arguments are found in both forms.
        let src: Vec<SyntaxNode> = match kids.first() {
            Some(c) if c.kind() == SyntaxKind::Call => real_children(c),
            _ => kids.clone(),
        };
        let name_pos = src.iter().position(|k| k.kind() == SyntaxKind::Name);
        let raw = name_pos.map(|i| self.text(&src[i])).unwrap_or_default();
        let fname = raw
            .rsplit('.')
            .next()
            .unwrap_or(raw.as_str())
            .to_ascii_lowercase();
        let name = if TEXTIO_PROCS.contains(&fname.as_str()) {
            format!("$textio_{fname}")
        } else {
            fname
        };
        let (args, arg_nodes, named) = self.call_stmt_args(&src, name_pos);
        if let Some(stmt) = self.prot_method_call(&raw, &name, &args) {
            return stmt;
        }
        let name = if name == "finish" {
            "$env_finish".to_string()
        } else {
            name
        };
        // Named procedure arguments bind by formal name (see
        // `order_named_call_args`); a default-filled gap carries no node
        // and omits its shape bind. Unresolved names keep the positional
        // lowering and its shape binds.
        let (args, shapes) = match self.order_named_call_args(&name, &args, &arg_nodes, &named) {
            Some((ordered, nodes)) => {
                let shapes = self.call_shape_binds_opt(&name, &ordered, &nodes);
                (ordered, shapes)
            }
            None => {
                // A user procedure's shape-bound formals take the actuals'
                // ranges: bind what the actual's shape resolves to, omit
                // the rest.
                let shapes = self.call_shape_binds(&name, &args, &arg_nodes);
                (args, shapes)
            }
        };
        Stmt::SysCall { name, args, shapes }
    }

    /// Protected-type method dispatch for call statements: `obj.m(args);`
    /// on a protected object lowers to `$callmethod::t::m(obj, …)`, and a
    /// bare `m(args);` inside a protected-type body lowers to a self-call.
    /// `None` when the callee is not a method.
    fn prot_method_call(&mut self, raw: &str, name: &str, args: &[Expr]) -> Option<Stmt> {
        if let Some(dot) = raw.find('.') {
            let (base, m) = (&raw[..dot], raw[dot + 1..].to_ascii_lowercase());
            if let Some(id) = self.sig_id(base) {
                if let Some(t) = self.sig_prot.get(&id).cloned() {
                    let is_method = self
                        .prot_types
                        .get(&t)
                        .is_some_and(|p| p.methods.contains(&m));
                    if is_method {
                        let mut args2 = vec![Expr::Sig(id)];
                        args2.extend(args.iter().cloned());
                        return Some(Stmt::SysCall {
                            name: format!("$callmethod::{}::{}", t, m),
                            args: args2,
                            shapes: Vec::new(),
                        });
                    }
                }
            }
        }
        if let Some(t) = self.prot_body_ctx.clone() {
            if self
                .prot_types
                .get(&t)
                .is_some_and(|p| p.methods.iter().any(|m| m == name))
            {
                let mut args2 = vec![Expr::Call {
                    name: "$this".into(),
                    args: vec![],
                    shapes: Vec::new(),
                }];
                args2.extend(args.iter().cloned());
                return Some(Stmt::SysCall {
                    name: format!("$callmethod::{}::{}", t, name),
                    args: args2,
                    shapes: Vec::new(),
                });
            }
        }
        None
    }

    /// Collect a call statement's argument expressions. Association keys
    /// (`name => value`) are not arguments: drop a bare Name immediately
    /// followed by `=>`. Every other bare Name is a real positional
    /// argument — e.g. a variable passed to a user procedure — and must be
    /// kept; it may reference something from an unseen package/context, so
    /// it lowers leniently to a placeholder, like port-map association
    /// actuals.
    fn call_stmt_args(
        &mut self,
        src: &[SyntaxNode],
        name_pos: Option<usize>,
    ) -> (Vec<Expr>, Vec<SyntaxNode>, NamedArgs) {
        let (nodes, named) = match self.named_call_args(src) {
            Some((nodes, named)) => (nodes, named),
            None => {
                let is_assoc_key: Vec<bool> = src
                    .iter()
                    .enumerate()
                    .map(|(i, k)| {
                        k.kind() == SyntaxKind::Name
                            && src
                                .get(i + 1)
                                .map(|n| self.text(n) == "=>")
                                .unwrap_or(false)
                    })
                    .collect();
                let nodes: Vec<SyntaxNode> = src
                    .iter()
                    .enumerate()
                    .filter(|(i, k)| {
                        Some(*i) != name_pos && is_expr_node(k.kind()) && !is_assoc_key[*i]
                    })
                    .map(|(_, k)| k.clone())
                    .collect();
                (nodes, Vec::new())
            }
        };
        let args = nodes
            .iter()
            .map(|k| {
                if k.kind() == SyntaxKind::Name {
                    self.suppress_err += 1;
                    let e = self.lower_expr(k, &self.consts.clone());
                    self.suppress_err -= 1;
                    e
                } else {
                    self.lower_expr(k, &self.consts.clone())
                }
            })
            .collect();
        (args, nodes, named)
    }

    pub(super) fn lower_if(&mut self, s: &SyntaxNode) -> Stmt {
        // Children: cond expr, then stmts..., then for each `elsif`: Ident,
        // cond expr, stmts...; an `else`: Ident + stmts....
        let kids = real_children(s);
        let mut branches: Vec<(Option<Expr>, Vec<&SyntaxNode>)> = Vec::new();
        let mut cur_cond: Option<Expr> = None;
        let mut cur_stmts: Vec<&SyntaxNode> = Vec::new();
        let mut pending_cond = false;
        for k in &kids {
            match k.kind() {
                SyntaxKind::Ident => {
                    let w = self.kw(k);
                    if (w == "elsif" || w == "else") && cur_cond.is_some() {
                        branches.push((cur_cond.take(), std::mem::take(&mut cur_stmts)));
                        pending_cond = w == "elsif";
                    }
                }
                _ if is_expr_node(k.kind()) && pending_cond => {
                    cur_cond = Some(self.lower_expr(k, &self.consts.clone()));
                    pending_cond = false;
                }
                _ if is_expr_node(k.kind()) && cur_cond.is_none() => {
                    cur_cond = Some(self.lower_expr(k, &self.consts.clone()));
                }
                _ if is_stmt_node(k.kind()) => cur_stmts.push(k),
                _ => {}
            }
        }
        branches.push((cur_cond, cur_stmts));
        // Fold into nested If from the inside out.
        let mut result = Stmt::Null;
        for (cond, stmts) in branches.into_iter().rev() {
            let body = {
                let ss: Vec<Stmt> = stmts.iter().map(|k| self.lower_seq_stmt(k)).collect();
                if ss.len() == 1 {
                    hdl_syntax::expect_invariant!(ss.into_iter().next(), "checked ss.len() == 1")
                } else {
                    Stmt::Block(ss)
                }
            };
            result = Stmt::If {
                cond: cond.unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 1))),
                then: Box::new(body),
                els: Some(Box::new(result)),
            };
        }
        result
    }

    pub(super) fn lower_case(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        let matching = kids.iter().any(|k| k.kind() == SyntaxKind::Matching);
        let expr = kids.iter().find(|k| is_expr_node(k.kind()));
        let expr = expr
            .map(|k| self.lower_expr(k, &self.consts.clone()))
            .unwrap_or_else(|| Expr::Lit(Value::x(1)));
        let mut items: Vec<(Vec<Expr>, Stmt)> = Vec::new();
        let mut default = None;
        for item in kids.iter().filter(|k| k.kind() == SyntaxKind::CaseItem) {
            let ik = real_children(item);
            let is_others = ik.iter().any(|k| k.kind() == SyntaxKind::Others);
            let mut conds: Vec<Expr> = Vec::new();
            let mut i = 0;
            while i < ik.len() {
                let k = &ik[i];
                // A range choice `when lo to hi` / `lo downto hi`: the parser
                // emits the two bounds and the direction keyword as flat
                // children of the CaseItem.
                if i + 2 < ik.len()
                    && is_expr_node(k.kind())
                    && (self.kw(&ik[i + 1]) == "to" || self.kw(&ik[i + 1]) == "downto")
                    && is_expr_node(ik[i + 2].kind())
                {
                    let asc = self.kw(&ik[i + 1]) == "to";
                    conds.push(Expr::Call {
                        name: "$case_range".into(),
                        args: vec![
                            self.lower_expr(k, &self.consts.clone()),
                            self.lower_expr(&ik[i + 2], &self.consts.clone()),
                            Expr::Lit(Value::from_u64(32, asc as u64)),
                        ],
                        shapes: Vec::new(),
                    });
                    i += 3;
                } else if is_expr_node(k.kind()) && k.kind() != SyntaxKind::Others {
                    conds.push(self.lower_expr(k, &self.consts.clone()));
                    i += 1;
                } else {
                    i += 1;
                }
            }
            let body = self.lower_seq_block(item);
            if is_others {
                default = Some(Box::new(body));
            } else {
                items.push((conds, body));
            }
        }
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        }
    }
}
