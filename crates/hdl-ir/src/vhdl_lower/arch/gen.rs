//! Generate-statement lowering: for/if/case generate unrolling at lower
//! time, the shared body/label helpers, and the generate-header range
//! machinery. Split out of `arch.rs` to keep every function at its
//! standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Split a generate/block body into declarative items and concurrent
    /// statements (the parser keeps them as flat trailing children).
    pub(super) fn gen_body(&self, after: &[SyntaxNode]) -> (Vec<SyntaxNode>, Vec<SyntaxNode>) {
        let mut decls = Vec::new();
        let mut stmts = Vec::new();
        for k in after {
            if k.kind() == SyntaxKind::Ident {
                continue;
            }
            if is_decl_kind(k.kind()) {
                decls.push(k.clone());
            } else {
                stmts.push(k.clone());
            }
        }
        (decls, stmts)
    }

    /// Label of a concurrent statement, when the parser kept one as a
    /// preceding sibling (`lane_gen : for i in …` — non-instantiation labels
    /// stay outside the statement node). Only a `label :` immediately before
    /// the statement counts; anything else is not a label.
    pub(crate) fn stmt_label(&self, s: &SyntaxNode) -> Option<String> {
        let parent = s.parent()?;
        let kids = real_children(parent);
        let pos = kids.iter().position(|k| k.span() == s.span())?;
        let colon = kids.get(pos.checked_sub(1)?)?;
        if colon.kind() != SyntaxKind::Punct || self.text(colon) != ":" {
            return None;
        }
        let label = kids.get(pos.checked_sub(2)?)?;
        (label.kind() == SyntaxKind::Ident).then(|| self.text(label).to_string())
    }

    /// Label a for-generate iteration's scope element is built from: the
    /// generate's label, falling back to the loop variable's name when the
    /// generate is unlabeled (`lane_gen`, `i`).
    pub(super) fn gen_label(&self, s: &SyntaxNode, var: Option<&str>) -> String {
        self.stmt_label(s)
            .or_else(|| var.map(str::to_string))
            .unwrap_or_else(|| "gen".to_string())
    }

    /// Lower the declarative items of a generate/block body. When `fresh` is
    /// set (for-generate iterations) existing signal bindings are dropped
    /// first, so each iteration gets its own signal.
    pub(super) fn lower_gen_decls(
        &mut self,
        module: &mut ModuleIr,
        decls: &[SyntaxNode],
        fresh: bool,
    ) {
        // Pre-register function stubs (see the architecture declarative
        // pass): recursive calls inside a body must lower as calls, not as
        // indexes of the function-name result slot.
        for d in decls {
            if d.kind() == SyntaxKind::Function && self.subprogram_is_function(d) {
                if let Some(stub) = self.subprogram_stub(d) {
                    self.register_func(stub);
                }
            }
        }
        for d in decls {
            if fresh && matches!(d.kind(), SyntaxKind::SignalDecl | SyntaxKind::VariableDecl) {
                Self::remove_signal_names_from_scope(self, d);
            }
            match d.kind() {
                SyntaxKind::SignalDecl | SyntaxKind::VariableDecl => {
                    self.lower_signal_decl(module, d)
                }
                SyntaxKind::ConstantDecl => self.lower_gen_constant(module, d, fresh),
                SyntaxKind::TypeDecl => self.lower_type_decl(d),
                SyntaxKind::SubtypeDecl => self.lower_subtype_decl(d),
                SyntaxKind::ViewDecl => self.lower_view_decl(d),
                SyntaxKind::AliasDecl => self.lower_alias_decl(d),
                SyntaxKind::AttrDecl => {
                    self.register_attr_decl(d);
                }
                SyntaxKind::UseClause => self.merge_use_clause(d),
                SyntaxKind::PackageInst => self.register_package_inst(d),
                SyntaxKind::FileDecl => self.lower_file_decl(d),
                SyntaxKind::PortClause => self.lower_port_clause(module, d),
                SyntaxKind::Function if self.subprogram_is_function(d) => {
                    self.lower_function_decl(module, d)
                }
                SyntaxKind::GenericClause => {
                    // Block-header generics: register as constants so port
                    // constraints see them (not module params).
                    self.lower_generic_decls(d, &HashMap::new());
                }
                _ => {}
            }
        }
    }

    /// Fresh signal/variable declarations inside a generate shadow the
    /// enclosing scope's same-named constants: drop those names from the
    /// const map so the inner declaration binds (see the caller).
    fn remove_signal_names_from_scope(&mut self, d: &SyntaxNode) {
        let dk = real_children(d);
        if let Some(colon) = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        {
            for k in &dk[..colon] {
                if k.kind() == SyntaxKind::Name {
                    self.names.remove(&self.text(k));
                }
            }
        }
    }

    /// Generate-local constant: for-generate iterations keep the X
    /// binding (per-iteration slots would collide on the plain name);
    /// if-generate and block bodies elaborate once, so their constants
    /// slot like architecture-level ones.
    fn lower_gen_constant(&mut self, module: &mut ModuleIr, d: &SyntaxNode, fresh: bool) {
        if fresh {
            self.lower_constant_decl(None, d);
        } else {
            self.lower_constant_decl(Some(module), d);
        }
        self.materialize_const(module, d);
    }

    /// `for i in lo to/ downto hi generate … end generate;` — unrolled at
    /// lower time with the loop variable as a constant per iteration.
    pub(super) fn lower_gen_for(
        &mut self,
        module: &mut ModuleIr,
        s: &SyntaxNode,
        proc_idx: &mut usize,
    ) {
        let kids = real_children(s);
        let (var, gen_pos, in_pos, downto) = self.gen_for_vars(&kids);
        if gen_pos >= kids.len() {
            return;
        }
        let (exprs, env, range_nodes) = self.gen_range_exprs(&kids, in_pos, gen_pos);
        // `for i in x'range generate` — a single attribute expression, not
        // two discrete bounds. Resolve the bounds exactly as the sequential
        // for-loop does (constant's initializer dims, then the shared
        // signal/type/memory rules), so generate loops over array constants
        // unroll instead of being silently skipped.
        let attr_bounds = kids.iter().take(gen_pos).find_map(|k| match k.kind() {
            SyntaxKind::Attr => self.gen_range_attr_bounds(k),
            SyntaxKind::Range => real_children(k)
                .iter()
                .find(|c| c.kind() == SyntaxKind::Attr)
                .and_then(|at| self.gen_range_attr_bounds(at)),
            _ => None,
        });
        let Some((lo, hi, downto)) =
            self.resolve_gen_bounds(s, attr_bounds, downto, &exprs, &env, &range_nodes)
        else {
            // A for-generate whose range hangs on an unconstrained port is
            // sized by the actual only at elaboration — unroll it as a
            // runtime loop inside an implicit process instead of skipping.
            if self.lower_deferred_gen_for(module, s, proc_idx) {
                return;
            }
            return;
        };
        let (decls, body) = self.gen_body(&kids[gen_pos + 1..]);
        // Generate-local declarations and the loop parameter are scoped to
        // the generate (LRM 11.2): snapshot the const map so a constant
        // declared inside the generate does not leak into statements
        // lowered after it.
        let saved_consts = self.consts.clone();
        let Some(n) = self.gen_iter_count(s, lo, hi, downto) else {
            return;
        };
        self.trace_gen_range(s, lo, hi, downto, n, &exprs);
        let vals: Vec<u64> = if downto {
            (hi..=lo).rev().take(n as usize).collect()
        } else {
            (lo..=hi).take(n as usize).collect()
        };
        let gen_label = self.gen_label(s, var.as_deref());
        for v in vals {
            if let Some(var) = &var {
                Rc::make_mut(&mut self.consts).insert(var.clone(), Value::from_u64(32, v));
            }
            self.gen_path.push(format!("{gen_label}({v})"));
            self.lower_gen_decls(module, &decls, true);
            for k in &body {
                self.lower_conc_stmt(module, k, proc_idx);
            }
            self.gen_path.pop();
        }
        self.consts = saved_consts;
    }

    /// For-generate header scan: loop variable, the `generate` keyword
    /// position (where the body starts), the `in` keyword position (where
    /// the range expressions start), and the range direction.
    pub(super) fn gen_for_vars(&self, kids: &[SyntaxNode]) -> (Option<String>, usize, usize, bool) {
        let var = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k).to_ascii_lowercase());
        let gen_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "generate")
            .unwrap_or(kids.len());
        let in_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "in")
            .unwrap_or(0);
        let downto = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "downto");
        (var, gen_pos, in_pos, downto)
    }

    /// Lower the range expressions between `in` and `generate` with a const
    /// environment snapshot; returns them with the environment and the
    /// source nodes (for the unbound-generic suppression check).
    fn gen_range_exprs(
        &mut self,
        kids: &[SyntaxNode],
        in_pos: usize,
        gen_pos: usize,
    ) -> (Vec<Expr>, Rc<HashMap<String, Value>>, Vec<SyntaxNode>) {
        let range_nodes: Vec<SyntaxNode> = kids
            .iter()
            .enumerate()
            .filter(|(i, k)| *i > in_pos && *i < gen_pos && is_expr_node(k.kind()))
            .map(|(_, k)| (*k).clone())
            .collect();
        let env = self.consts.clone();
        let exprs: Vec<Expr> = range_nodes
            .iter()
            .map(|k| self.lower_expr(k, &env))
            .collect();
        (exprs, env, range_nodes)
    }

    /// Constant bounds of a for-generate range: an attribute range resolves
    /// through the shared generate-attr rule, plain bound expressions fold
    /// via `ce_env`. A range hanging on an unbound formal generic is
    /// constant per instance (the generic map rebinds it) — same reasoning
    /// as the constant-initializer suppression — and is skipped silently;
    /// only a non-generic non-constant range warns. `None` = do not unroll.
    fn resolve_gen_bounds(
        &mut self,
        s: &SyntaxNode,
        attr: Option<(Expr, Expr, bool)>,
        downto: bool,
        exprs: &[Expr],
        env: &Rc<HashMap<String, Value>>,
        range_nodes: &[SyntaxNode],
    ) -> Option<(u64, u64, bool)> {
        let ev = |e: &Expr| self.ce_env(e, env).and_then(|v| v.to_u64());
        if let Some((a, b, dt)) = attr {
            return match (ev(&a), ev(&b)) {
                (Some(a), Some(b)) => Some((a, b, dt)),
                _ => None,
            };
        }
        if exprs.len() < 2 {
            return None;
        }
        let (Some(lo), Some(hi)) = (ev(&exprs[0]), ev(&exprs[1])) else {
            if !range_nodes.iter().any(|k| self.refs_unset_generic(k)) {
                self.warn(s.span(), "generate range is not constant; skipped");
            }
            return None;
        };
        Some((lo, hi, downto))
    }

    /// Iteration count of a for-generate range. Bounds may be real-typed
    /// (invalid VHDL) whose f64 bit pattern reads as a huge u64; check the
    /// iteration count before allocating. Bounds fold in 32-bit arithmetic,
    /// so a negative bound (`0 TO C_N - 2` with C_N = 1) arrives wrapped —
    /// interpret a 32-bit pair as signed, which makes the comparison exact.
    /// A null discrete range is legal VHDL (the generate produces nothing)
    /// and must be skipped silently; only a range over the iteration cap
    /// stays a warning.
    fn gen_iter_count(&mut self, s: &SyntaxNode, lo: u64, hi: u64, downto: bool) -> Option<u64> {
        let both32 = lo <= u64::from(u32::MAX) && hi <= u64::from(u32::MAX);
        let (a, b) = if both32 {
            (i64::from(lo as u32 as i32), i64::from(hi as u32 as i32))
        } else {
            (lo as i64, hi as i64)
        };
        let n = (if downto {
            a.checked_sub(b)
        } else {
            b.checked_sub(a)
        })
        .and_then(|d| d.checked_add(1))
        .filter(|&n| n > 0 && n <= 1 << 20)
        .map(|n| n as u64);
        let Some(n) = n else {
            let null_range = if downto { a < b } else { b < a };
            if !null_range {
                self.warn(
                    s.span(),
                    "generate loop range is not a constant discrete range (or too large); skipped",
                );
            }
            return None;
        };
        Some(n)
    }

    /// Genrange trace: dump the resolved bounds when the debug knob is on
    /// for larger loops. An attribute range (`x'range`) has no discrete
    /// bound expressions — print the resolved literals instead.
    fn trace_gen_range(
        &self,
        s: &SyntaxNode,
        lo: u64,
        hi: u64,
        downto: bool,
        n: u64,
        exprs: &[Expr],
    ) {
        if !crate::debug::TRACE_GENRANGE.load(std::sync::atomic::Ordering::Relaxed) || n <= 64 {
            return;
        }
        let sf = self.db.file(s.span().file);
        let (line, _col) = sf.line_col(s.span().start);
        let (lo_expr, hi_expr) = match (exprs.first(), exprs.get(1)) {
            (Some(a), Some(b)) => (a.clone(), b.clone()),
            _ => (
                Expr::Lit(Value::from_u64(32, lo)),
                Expr::Lit(Value::from_u64(32, hi)),
            ),
        };
        eprintln!(
            "genrange lo={} hi={} downto={} n={} {}:{} lo_expr {:.80?} hi_expr {:.80?}",
            lo,
            hi,
            downto,
            n,
            sf.name(),
            line,
            lo_expr,
            hi_expr,
        );
    }

    /// Bounds of an `x'range` / `x'reverse_range` attribute in a generate
    /// loop header. The generate unrolls at lower time, so a constant's
    /// initializer-recorded `obj_dims` resolves first; objects without it
    /// fall through to the sequential for-loop's shared resolution
    /// (signal dims, type dims, flat slots, materialized memories).
    fn gen_range_attr_bounds(&self, at: &SyntaxNode) -> Option<(Expr, Expr, bool)> {
        let ak = real_children(at);
        let attr = ak
            .iter()
            .rfind(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        if attr != "range" && attr != "reverse_range" {
            return None;
        }
        let bn = ak
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))?;
        let reverse = attr == "reverse_range";
        // Constant with initializer-derived dims: first dim, honoring the
        // recorded direction (`obj_asc`, ascending for value-shaped dims).
        let key = bn.to_ascii_lowercase();
        if let Some(&(lo, sz)) = self.obj_dims.get(&key).and_then(|d| d.first()) {
            let asc = self
                .obj_asc
                .get(&key)
                .and_then(|a| a.first())
                .copied()
                .unwrap_or(true);
            let hi = lo + sz as i64 - 1;
            // (start, end, downto) — `make_for`/`lower_gen_for` convention:
            // the loop starts at the left bound, counting down for `downto`.
            let (a, b, dt) = match (asc, reverse) {
                (true, false) | (false, true) => (lo, hi, false),
                (true, true) | (false, false) => (hi, lo, true),
            };
            return Some((
                Expr::Lit(Value::from_u64(32, a as u64)),
                Expr::Lit(Value::from_u64(32, b as u64)),
                dt,
            ));
        }
        self.for_range_attr_bounds(&bn, reverse, 0)
    }
}

/// One if-generate branch: the leading keyword (`if`/`elsif`/`else`), its
/// (optional) condition, and the body split. `else` carries no condition.
struct GenIfSeg {
    kw: String,
    cond: Option<SyntaxNode>,
    decls: Vec<SyntaxNode>,
    stmts: Vec<SyntaxNode>,
}

impl<'a> Lower<'a> {
    /// Split an if-generate into branches at if/elsif/else. Within a branch
    /// the condition comes before `generate`, declarations between
    /// `generate` and `begin`, and statements after `begin`.
    fn gen_if_segments(&self, kids: &[SyntaxNode]) -> Vec<GenIfSeg> {
        let mut segs: Vec<GenIfSeg> = Vec::new();
        let mut seen_generate = false;
        for k in kids {
            let w = if k.kind() == SyntaxKind::Ident {
                self.kw(k)
            } else {
                String::new()
            };
            match w.as_str() {
                "if" | "elsif" | "else" => {
                    segs.push(GenIfSeg {
                        kw: w,
                        cond: None,
                        decls: Vec::new(),
                        stmts: Vec::new(),
                    });
                    seen_generate = false;
                }
                "generate" => seen_generate = true,
                _ => {
                    if let Some(seg) = segs.last_mut() {
                        if !seen_generate && seg.cond.is_none() && is_expr_node(k.kind()) {
                            seg.cond = Some(k.clone());
                        } else if k.kind() != SyntaxKind::Ident {
                            if is_decl_kind(k.kind()) {
                                seg.decls.push(k.clone());
                            } else {
                                seg.stmts.push(k.clone());
                            }
                        }
                    }
                }
            }
        }
        segs
    }

    /// `if cond generate … [elsif …] [else …] end if generate;` — the first
    /// branch whose condition is constant-true is lowered.
    pub(super) fn lower_gen_if(
        &mut self,
        module: &mut ModuleIr,
        s: &SyntaxNode,
        proc_idx: &mut usize,
    ) {
        let kids = real_children(s);
        // The generate's label scopes the body in the hierarchy (LRM 14.3):
        // without it a same-named instance inside the generate and one at
        // architecture level collapse into one path (the float_log2
        // low_precision float_delayline collision).
        let gen_label = self.stmt_label(s);
        for seg in self.gen_if_segments(&kids) {
            let take = if seg.kw == "else" {
                true
            } else {
                seg.cond
                    .map(|c| {
                        let env = self.consts.clone();
                        let e = self.lower_expr(&c, &env);
                        self.ce_env(&e, &env)
                            .and_then(|v| v.to_u64())
                            .map(|n| n != 0)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false)
            };
            if take {
                if let Some(lbl) = &gen_label {
                    self.gen_path.push(lbl.clone());
                }
                self.lower_scoped(module, &seg.decls, &seg.stmts, proc_idx);
                if gen_label.is_some() {
                    self.gen_path.pop();
                }
                return;
            }
        }
    }
}

/// One case-generate alternative: lowered choice expressions, the body
/// split, and the `when others` fallback flag.
struct GenCaseArm {
    choices: Vec<Expr>,
    decls: Vec<SyntaxNode>,
    stmts: Vec<SyntaxNode>,
    others: bool,
}

impl<'a> Lower<'a> {
    /// Lower one `when c => body` alternative: the choice expressions, the
    /// body split at `=>`, and whether it is `when others`.
    fn gen_case_arm(&mut self, item: &SyntaxNode, env: &Rc<HashMap<String, Value>>) -> GenCaseArm {
        let ik = real_children(item);
        let others = ik.iter().any(|k| k.kind() == SyntaxKind::Others);
        let choices: Vec<Expr> = ik
            .iter()
            .filter(|k| is_expr_node(k.kind()) && k.kind() != SyntaxKind::Others)
            .map(|k| self.lower_expr(k, env))
            .collect();
        let arrow = ik
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=")
            .unwrap_or(ik.len());
        let after_arrow = if arrow < ik.len() {
            &ik[arrow + 1..]
        } else {
            &ik[arrow..]
        };
        let (decls, stmts) = self.gen_body(after_arrow);
        GenCaseArm {
            choices,
            decls,
            stmts,
            others,
        }
    }

    /// `case sel generate when c => … [when others => …] end case generate;`
    /// — first matching alternative is lowered.
    pub(super) fn lower_gen_case(
        &mut self,
        module: &mut ModuleIr,
        s: &SyntaxNode,
        proc_idx: &mut usize,
    ) {
        let kids = real_children(s);
        let env = self.consts.clone();
        let sel_pos = kids
            .iter()
            .position(|k| is_expr_node(k.kind()))
            .unwrap_or(kids.len());
        let sel = self.lower_expr(&kids[sel_pos], &env);
        let sel_v = self.ce_env(&sel, &env).and_then(|v| v.to_u64());
        let mut others: Option<GenCaseArm> = None;
        for item in kids.iter().filter(|k| k.kind() == SyntaxKind::CaseItem) {
            let arm = self.gen_case_arm(item, &env);
            let matches = arm.others
                || sel_v
                    .map(|sv| {
                        arm.choices
                            .iter()
                            .any(|c| self.ce_env(c, &env).and_then(|v| v.to_u64()) == Some(sv))
                    })
                    .unwrap_or(false);
            if matches {
                let GenCaseArm { decls, stmts, .. } = arm;
                // Same scoping rule as if-generate: the statement's label is
                // a hierarchical-path segment for the taken alternative.
                let gen_label = self.stmt_label(s);
                if let Some(lbl) = &gen_label {
                    self.gen_path.push(lbl.clone());
                }
                self.lower_scoped(module, &decls, &stmts, proc_idx);
                if gen_label.is_some() {
                    self.gen_path.pop();
                }
                return;
            }
            if arm.others {
                others = Some(arm);
            }
        }
        if let Some(arm) = others {
            self.lower_scoped(module, &arm.decls, &arm.stmts, proc_idx);
        }
    }
}
