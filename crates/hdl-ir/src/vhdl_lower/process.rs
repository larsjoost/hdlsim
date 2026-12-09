//! Process and concurrent-assignment lowering: processes and their variables, sensitivity lists, concurrent asserts, waveform elements, and selected/conditional assignment.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn lower_process(
        &mut self,
        module: &mut ModuleIr,
        p: &SyntaxNode,
        idx: usize,
    ) -> ProcessIr {
        let kids = real_children(p);
        let mut sens = Sens::List(Vec::new());
        let mut stmt_nodes: Vec<SyntaxNode> = Vec::new();
        let mut local_fns: Vec<SyntaxNode> = Vec::new();
        // Names this process's variable declarations bind, with their
        // previous meanings — restored after the body below.
        let mut bound_vars: Vec<(String, Option<SigId>)> = Vec::new();
        for k in &kids {
            match k.kind() {
                SyntaxKind::SensList => {
                    sens = self.lower_sens_list(k);
                }
                SyntaxKind::Function if self.subprogram_is_function(k) => {
                    if let Some(stub) = self.subprogram_stub(k) {
                        self.register_unit_func(stub);
                    }
                    local_fns.push(k.clone());
                }
                SyntaxKind::SignalDecl
                | SyntaxKind::VariableDecl
                | SyntaxKind::ConstantDecl
                | SyntaxKind::TypeDecl
                | SyntaxKind::SubtypeDecl
                | SyntaxKind::AliasDecl
                | SyntaxKind::AttrDecl => {
                    // Process-local declarations.
                    self.lower_process_decl(module, k, idx, &mut bound_vars);
                }
                SyntaxKind::UseClause => self.merge_use_clause(k),
                SyntaxKind::PackageInst => self.register_package_inst(k),
                SyntaxKind::FileDecl => self.lower_file_decl(k),
                _ if is_stmt_node(k.kind()) => stmt_nodes.push(k.clone()),
                _ => {}
            }
        }
        // Process-local functions (`function prefix return string is ...`):
        // register them so bare parameterless calls (`prefix & "..."`) resolve.
        self.register_local_fns(&local_fns);
        self.extra_base = module.signals.len();
        self.extra_signals.clear();
        let body = self.process_body(&stmt_nodes);
        // Un-bind this process's variables (reverse order undoes shadowing
        // within the process too): later processes and the architecture
        // must resolve those names to their own declarations again.
        self.restore_bound_vars(&bound_vars);
        for sig in self.extra_signals.drain(..) {
            module.signals.push(sig);
        }
        // VHDL processes always loop: with a sensitivity list they re-run on
        // each event; without one they re-run from the top, suspending only
        // at waits (empty sens = bare `always`, re-queued immediately).
        let kind = ProcKind::Always;
        let origin = self.process_origin(p, idx);
        let label = self.stmt_label(p).unwrap_or_default();
        ProcessIr {
            kind,
            sens,
            body,
            label,
            origin,
            gen_scope: self.gen_path.join("."),
            // VHDL processes execute once at t=0 (LRM 11.3), unlike a
            // Verilog `always @(...)` which waits for the first event.
            initial: true,
        }
    }

    /// Process-local functions (`function prefix return string is ...`):
    /// register them so bare parameterless calls (`prefix & "..."`) resolve.
    fn register_local_fns(&mut self, local_fns: &[SyntaxNode]) {
        for k in local_fns {
            if let Some(fi) = self.lower_function_node(k) {
                self.register_unit_func(fi);
            }
        }
    }

    /// One process-local declarative item (variable, constant, type,
    /// subtype, alias, or attribute).
    fn lower_process_decl(
        &mut self,
        module: &mut ModuleIr,
        k: &SyntaxNode,
        idx: usize,
        bound_vars: &mut Vec<(String, Option<SigId>)>,
    ) {
        match k.kind() {
            SyntaxKind::VariableDecl => {
                self.lower_process_var(module, k, idx, bound_vars);
            }
            SyntaxKind::ConstantDecl => {
                self.lower_constant_decl(None, k);
                self.materialize_const(module, k);
            }
            SyntaxKind::TypeDecl => self.lower_type_decl(k),
            SyntaxKind::SubtypeDecl => self.lower_subtype_decl(k),
            SyntaxKind::AliasDecl => self.lower_alias_decl(k),
            SyntaxKind::AttrDecl => {
                self.register_attr_decl(k);
            }
            _ => {}
        }
    }

    /// The process body: one statement → that statement; several → a block.
    fn process_body(&mut self, stmt_nodes: &[SyntaxNode]) -> Stmt {
        if stmt_nodes.len() == 1 {
            self.lower_seq_stmt(&stmt_nodes[0])
        } else {
            Stmt::Block(stmt_nodes.iter().map(|k| self.lower_seq_stmt(k)).collect())
        }
    }

    /// Un-bind this process's variables (reverse order undoes shadowing
    /// within the process too): later processes and the architecture must
    /// resolve those names to their own declarations again.
    fn restore_bound_vars(&mut self, bound_vars: &[(String, Option<SigId>)]) {
        for (n, prev) in bound_vars.iter().rev() {
            match prev {
                Some(id) => {
                    self.names.insert(n.clone(), *id);
                }
                None => {
                    self.names.remove(n);
                }
            }
        }
    }

    /// Name the process by source location in diagnostics. (The parser drops
    /// `label :` before building the node, so labels don't reach the CST.)
    fn process_origin(&self, p: &SyntaxNode, idx: usize) -> String {
        let sp = p.span();
        let f = self.db.file(sp.file);
        format!(
            "process #{} at {}:{}",
            idx,
            f.name(),
            f.line_col(sp.start).0
        )
    }

    pub(super) fn lower_sens_list(&mut self, s: &SyntaxNode) -> Sens {
        let mut edges = Vec::new();
        for c in real_children(s) {
            // The parser wraps postfix indexing (`arr(i)`, `data(7 downto 0)`)
            // in a Call/PartSelect node with the base Name nested first, so a
            // bare `SyntaxKind::Name` check silently drops indexed entries —
            // leaving the process with an empty sensitivity list, which the
            // sim treats as a bare `always` (infinite zero-delay re-run).
            // LRM 1076.4 puts the longest static prefix of each name in the
            // sensitivity set: for `arr(i)` that is `arr` itself.
            let name_node = match c.kind() {
                SyntaxKind::Name => Some(c.clone()),
                SyntaxKind::Call | SyntaxKind::PartSelect => real_children(&c)
                    .into_iter()
                    .find(|k| k.kind() == SyntaxKind::Name),
                _ => None,
            };
            let Some(name_node) = name_node else { continue };
            let name = self.text(&name_node);
            {
                // VHDL-2008 `process(all)`: sensitive to every signal read
                // (case-insensitive — vendor code writes `PROCESS (ALL)`).
                if name.eq_ignore_ascii_case("all") {
                    return Sens::All;
                }
                // Selected names (`bus_req_i.addr`, `arr(i).stb`) — sensitive to
                // the whole base signal.
                let base_name = name
                    .split(['.', '('])
                    .next()
                    .unwrap_or(name.as_str())
                    .to_string();
                let lookup = if base_name != name { &base_name } else { &name };
                if let Some(id) = self.sig_id(lookup) {
                    edges.push(Edge {
                        sig: id,
                        kind: EdgeKind::Any,
                        iff: None,
                    });
                } else if self
                    .pkg_sig_types
                    .contains_key(&lookup.to_ascii_lowercase())
                {
                    // Package-level signal (e.g. `signal runner` in a package
                    // declaration, used in `wait on runner`): placeholder.
                    let id = self.ensure_global_sig(lookup);
                    edges.push(Edge {
                        sig: id,
                        kind: EdgeKind::Any,
                        iff: None,
                    });
                } else {
                    self.err(
                        name_node.span(),
                        format!("unknown signal '{}' in sensitivity list", name),
                    );
                }
            }
        }
        Sens::List(edges)
    }

    /// Concurrent `assert cond report msg severity lvl;` → an always-process
    /// sensitive to the condition's signals, with the sequential assert as
    /// body. Runs once at t=0 like any VHDL process.
    pub(super) fn lower_conc_assert(&mut self, s: &SyntaxNode, idx: usize) -> ProcessIr {
        let body = self.lower_seq_stmt_impl(s);
        let mut sigs = Vec::new();
        if let Stmt::SysCall { args, .. } = &body {
            for a in args.iter().take(1) {
                a.collect_sigs(&mut sigs);
            }
        }
        // A condition without signals gives an empty sensitivity set: the
        // equivalent passive process runs once at initialization and never
        // re-fires. Lowering it as `Always` would make the kernel treat it
        // like a bare Verilog `always` and re-activate it every delta cycle
        // (generic-check asserts such as
        // `ASSERT (is_power_of_two(G_SIZE)) ...` would loop).
        let kind = if sigs.is_empty() {
            ProcKind::Initial
        } else {
            ProcKind::Always
        };
        ProcessIr {
            kind,
            sens: Sens::List(
                sigs.into_iter()
                    .map(|sig| Edge {
                        sig,
                        kind: EdgeKind::Any,
                        iff: None,
                    })
                    .collect(),
            ),
            body,
            label: self.stmt_label(s).unwrap_or_default(),
            origin: format!("concurrent assert #{idx}"),
            gen_scope: self.gen_path.join("."),
            initial: true,
        }
    }

    /// `unaffected` waveform element (a bare keyword child of the assignment
    /// statement, not an expression node).
    pub(super) fn is_unaffected_val(&self, n: &SyntaxNode) -> bool {
        n.kind() == SyntaxKind::Ident && self.kw(n) == "unaffected"
    }

    /// One waveform element: `expr [after t] [when c]`.
    pub(super) fn waveform_elems(&self, kids: &[SyntaxNode], start: usize) -> Vec<WaveElem> {
        // Waveform elements: `expr [after t] [when c]`, comma-separated, or the
        // conditional form `expr when c else expr [when c]... [else expr]`.
        // A leading `transport` keyword sets the transport flag on all elements.
        let is_transport = kids[start..]
            .iter()
            .take_while(|k| !is_expr_node(k.kind()))
            .any(|k| self.kw(k) == "transport");
        let mut elems: Vec<WaveElem> = Vec::new();
        let mut cur: Option<WaveElem> = None;
        let mut i = start;
        while i < kids.len() {
            let k = &kids[i];
            match self.kw(k).as_str() {
                "after" | "when" => {
                    if let Some(e) = kids.get(i + 1).filter(|e| is_expr_node(e.kind())) {
                        self.attach_after_when(&mut cur, self.kw(k) == "after", e);
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                "else" => {
                    cur = self.flush_start_wave(
                        &mut elems,
                        cur.take(),
                        kids.get(i + 1).filter(|e| is_expr_node(e.kind())),
                        is_transport,
                    );
                    i += if cur.is_some() { 2 } else { 1 };
                }
                "unaffected" if k.kind() == SyntaxKind::Ident => {
                    cur = self.flush_start_wave(&mut elems, cur.take(), Some(k), is_transport);
                    i += 1;
                }
                _ if is_expr_node(k.kind()) => {
                    cur = self.flush_start_wave(&mut elems, cur.take(), Some(k), is_transport);
                    i += 1;
                }
                _ => i += 1,
            }
        }
        if let Some(mut c) = cur {
            c.transport = is_transport;
            elems.push(c);
        }
        elems
    }

    /// Attach an `after t` (delay) or `when c` (condition) expression to the
    /// element being built, if any.
    fn attach_after_when(&self, cur: &mut Option<WaveElem>, after: bool, e: &SyntaxNode) {
        if let Some(c) = cur.as_mut() {
            if after {
                c.delay = Some(e.clone());
            } else {
                c.cond = Some(e.clone());
            }
        }
    }

    /// Flush the element being built into `elems`, then start a new one
    /// valued `val` (`None` = flush only, no new element).
    fn flush_start_wave(
        &self,
        elems: &mut Vec<WaveElem>,
        cur: Option<WaveElem>,
        val: Option<&SyntaxNode>,
        transport: bool,
    ) -> Option<WaveElem> {
        if let Some(c) = cur {
            elems.push(c);
        }
        val.map(|v| WaveElem {
            val: v.clone(),
            delay: None,
            cond: None,
            transport,
        })
    }

    pub(super) fn lower_conc_assign(&mut self, s: &SyntaxNode, idx: usize) -> Option<ConcOut> {
        let kids = real_children(s);
        // Aggregate assignment target `(t0, t1, ...) <= v;` (LRM 11.5):
        // `parse_assign_target` keeps the element names as top-level kids,
        // which the single-name path below would misread as one target
        // plus stray waveform elements.
        if kids
            .first()
            .is_some_and(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "(")
        {
            if let Some(out) = self.lower_agg_target_assign(&kids) {
                return Some(out);
            }
        }
        let lhs_pos = kids.iter().position(|k| {
            k.kind() == SyntaxKind::Name
                || k.kind() == SyntaxKind::Call
                || k.kind() == SyntaxKind::PartSelect
        })?;
        let lhs = self.lower_expr(&kids[lhs_pos], &self.consts.clone());
        let elems = self.waveform_elems(&kids, lhs_pos + 1);
        if elems.is_empty() {
            return None;
        }
        let has_cond = elems.iter().any(|e| e.cond.is_some());
        let has_delay = elems.iter().any(|e| e.delay.is_some());
        if has_delay {
            let (stmts, rhs_sigs) = self.delayed_assign_stmts(&kids[lhs_pos], &lhs, &elems)?;
            return Some(self.delayed_proc(stmts, &rhs_sigs, idx, s));
        }
        if has_cond {
            let rhs = self.cond_waveform_rhs(&kids[lhs_pos], &lhs, &elems)?;
            return Some(ConcOut::Assign(AssignIr { lhs, rhs }));
        }
        // Plain waveform: the last element at t=0 wins (`unaffected`
        // elements add no transaction and are dropped).
        let elems: Vec<WaveElem> = elems
            .into_iter()
            .filter(|e| !self.is_unaffected_val(&e.val))
            .collect();
        let rhs = self.lower_rhs(&kids[lhs_pos], &elems.last()?.val, &self.consts.clone());
        Some(ConcOut::Assign(AssignIr { lhs, rhs }))
    }

    /// Aggregate assignment target `(t0, t1, ...) <= v;`: one element
    /// The bare-name target list of an aggregate assignment, plus the
    /// position of `<=` (the waveform starts right after it). `None` when
    /// the statement is not the shape the parser builds (`(a, b) <= v`).
    fn agg_target_names(&self, kids: &[SyntaxNode]) -> Option<(Vec<SyntaxNode>, usize)> {
        let close = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ")")?;
        // `<=` reaches the CST as one merged punct or as the `<` `=` pair.
        let le_pos = kids.iter().enumerate().position(|(i, k)| {
            k.kind() == SyntaxKind::Punct
                && (self.text(k) == "<="
                    || (self.text(k) == "<"
                        && kids.get(i + 1).is_some_and(|n| self.text(n) == "=")))
        })?;
        if close < 2 || close > le_pos {
            return None;
        }
        let mut targets: Vec<SyntaxNode> = Vec::new();
        for k in &kids[1..close] {
            match k.kind() {
                SyntaxKind::Name => targets.push(k.clone()),
                SyntaxKind::Punct if self.text(k) == "," => {}
                _ => return None, // not the bare-name target list the parser builds
            }
        }
        Some((targets, le_pos))
    }

    /// assign per target name, taking the RHS value left-to-right. The
    /// packed bit for positional slot `j` is `rhs_w - 1 - offset`: element
    /// 0 of an ascending range and element N-1 of a descending one both
    /// sit at the value's MSB, so one rule covers both directions.
    /// `None` (statement dropped, as before) unless every target width
    /// folds and the widths add up exactly — a function-call bound
    /// (`fun(15) downto 1`) or a value wider than the target list (the
    /// prefix consumption GHDL tolerates) stays a silent drop, not a
    /// compile error.
    fn lower_agg_target_assign(&mut self, kids: &[SyntaxNode]) -> Option<ConcOut> {
        let (targets, le_pos) = self.agg_target_names(kids)?;
        let elems = self.waveform_elems(kids, le_pos + 1);
        if elems.is_empty() {
            return None;
        }
        if elems.iter().any(|e| e.cond.is_some() || e.delay.is_some()) {
            // Conditional/delayed aggregate targets keep the historical
            // behavior (statement dropped): an error here would turn a
            // previously clean-compiling shape into a regression.
            return None;
        }
        let elems: Vec<WaveElem> = elems
            .into_iter()
            .filter(|e| !self.is_unaffected_val(&e.val))
            .collect();
        let rhs_node = elems.last()?.val.clone();
        let rhs = self.lower_rhs(&targets[0], &rhs_node, &self.consts.clone());
        let rhs_w = self.expr_width_est(&rhs);
        let mut assigns: Vec<AssignIr> = Vec::new();
        let mut offset = 0usize;
        for t in &targets {
            let te = self.lower_expr(t, &self.consts.clone());
            let tw = self.expr_width_est(&te);
            if offset + tw > rhs_w {
                return None;
            }
            let bit = rhs_w - 1 - offset;
            assigns.push(AssignIr {
                lhs: te,
                rhs: Expr::Idx {
                    e: Box::new(rhs.clone()),
                    i: Box::new(Expr::Lit(Value::from_u64(32, bit as u64))),
                },
            });
            offset += tw;
        }
        if offset != rhs_w {
            return None;
        }
        Some(ConcOut::Assigns(assigns))
    }

    /// Delayed waveform elements → `AssignDelayed` statements (one per
    /// non-`unaffected` element) plus the signals the values read. VHDL
    /// waveform: each element's delay is relative to the time the statement
    /// executes; `v after t` schedules a transaction at now + t WITHOUT
    /// suspending the process (LRM 11.3). `None` = every element
    /// `unaffected`: no assignment.
    fn delayed_assign_stmts(
        &mut self,
        lhs_node: &SyntaxNode,
        lhs: &Expr,
        elems: &[WaveElem],
    ) -> Option<(Vec<Stmt>, Vec<SigId>)> {
        let mut stmts = Vec::new();
        let mut rhs_sigs: Vec<SigId> = Vec::new();
        // A multi-element waveform's elements are part of one waveform: pulse
        // rejection between them is suppressed (transport-like) — only
        // at/after deletion applies.
        let multi = elems.iter().filter(|e| !self.is_unaffected_val(&e.val)).count() > 1;
        for e in elems {
            // `unaffected` element: schedules no transaction.
            if self.is_unaffected_val(&e.val) {
                continue;
            }
            let mut val = self.lower_rhs(lhs_node, &e.val, &self.consts.clone());
            if let Some(c) = &e.cond {
                // `v after t when c` — fold the condition into the value.
                val = Expr::Cond {
                    c: Box::new(self.lower_expr(c, &self.consts.clone())),
                    t: Box::new(val),
                    e: Box::new(Expr::Lit(Value::x(1))),
                };
            }
            val.collect_sigs(&mut rhs_sigs);
            let t_fs = match &e.delay {
                Some(d) => {
                    let dv = self.lower_expr(d, &self.consts.clone());
                    match self.ce(&dv) {
                        Some(v) => v.to_u64().unwrap_or(0), // X (unoverridden generic) -> 0
                        None => {
                            // Non-constant delay (e.g. `after Baud/2` with Baud a
                            // signal): not schedulable exactly — apply the
                            // transaction with no delay instead of dropping the
                            // whole assignment.
                            self.warn(d.span(), "non-constant waveform delay; treated as 0");
                            0
                        }
                    }
                }
                None => 0,
            };
            stmts.push(Stmt::AssignDelayed {
                lhs: lhs.clone(),
                rhs: val,
                delay: Expr::Lit(Value::from_u64(64, t_fs)),
                transport: e.transport || multi,
            });
        }
        if stmts.is_empty() {
            return None;
        }
        Some((stmts, rhs_sigs))
    }

    /// Wrap the delayed assignments in a process: a single statement bare,
    /// else a loop with a trailing `wait on <rhs signals>` so each RHS event
    /// re-executes the assignment (`clk <= not clk after 10 ns;` keeps
    /// ticking). The explicit Wait parks in `self.waiting`; no implicit
    /// sens re-park (which would miss the process's own writes). A waveform
    /// reading no signal schedules once, with no wake source.
    fn delayed_proc(
        &self,
        stmts: Vec<Stmt>,
        rhs_sigs: &[SigId],
        idx: usize,
        s: &SyntaxNode,
    ) -> ConcOut {
        let body = if stmts.len() == 1 {
            hdl_syntax::expect_invariant!(stmts.into_iter().next(), "checked stmts.len() == 1")
        } else {
            Stmt::Block(stmts)
        };
        let body = if rhs_sigs.is_empty() {
            body
        } else {
            let wake = Stmt::Wait {
                sens: rhs_sigs
                    .iter()
                    .map(|s| Edge {
                        sig: *s,
                        kind: EdgeKind::Any,
                        iff: None,
                    })
                    .collect(),
                body: Box::new(Stmt::Null),
            };
            Stmt::For {
                init: Box::new(Stmt::Null),
                cond: Expr::Lit(Value::from_u64(1, 1)),
                step: Box::new(Stmt::Null),
                body: Box::new(Stmt::Block(vec![body, wake])),
            }
        };
        ConcOut::Proc(ProcessIr {
            kind: ProcKind::Initial,
            sens: Sens::List(Vec::new()),
            body,
            label: self.stmt_label(s).unwrap_or_default(),
            origin: format!("concurrent assign #{}", idx),
            gen_scope: self.gen_path.join("."),
            initial: false,
        })
    }

    /// Conditional waveform → nested ternary, first true condition wins;
    /// a trailing `else unaffected` keeps the current value (self-assign).
    fn cond_waveform_rhs(
        &mut self,
        lhs_node: &SyntaxNode,
        lhs: &Expr,
        elems: &[WaveElem],
    ) -> Option<Expr> {
        let mut rhs: Option<Expr> = None;
        for e in elems.iter().rev() {
            let v = if self.is_unaffected_val(&e.val) {
                lhs.clone()
            } else {
                self.lower_rhs(lhs_node, &e.val, &self.consts.clone())
            };
            rhs = Some(match (&e.cond, rhs) {
                (Some(c), Some(r)) => Expr::Cond {
                    c: Box::new(self.lower_expr(c, &self.consts.clone())),
                    t: Box::new(v),
                    e: Box::new(r),
                },
                (Some(c), None) => Expr::Cond {
                    c: Box::new(self.lower_expr(c, &self.consts.clone())),
                    t: Box::new(v),
                    e: Box::new(Expr::Lit(Value::x(1))),
                },
                (None, r) => r.unwrap_or(v),
            });
        }
        rhs
    }
}
