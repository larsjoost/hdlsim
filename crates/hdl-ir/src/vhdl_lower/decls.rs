//! Object-declaration lowering: aliases, signals, files, constants (module- and function-local), and protected-method stubs.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

use super::*;

mod alias;
mod constant;
mod signal;

impl<'a> Lower<'a> {
    /// `file f [, g] : text [open <mode> is "path"];` — bind each file name to
    /// its path as a string constant (`input`/`output` default to the
    /// stdin/stdout markers), so textio syscalls can find the file at runtime.
    pub(super) fn lower_file_decl(&mut self, d: &SyntaxNode) {
        let kids = real_children(d);
        let Some(colon) = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        else {
            return;
        };
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.kw(k))
            .collect();
        let path = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Literal)
            .map(|k| self.text(k).trim_matches('"').to_string());
        for n in names {
            let p = match &path {
                Some(p) => p.clone(),
                None if n == "input" => "stdin".to_string(),
                None if n == "output" => "stdout".to_string(),
                // Path-less file: a unique marker constant, resolved at
                // runtime — `$textio_file_open` binds it to the actual path
                // (kernel-side map), writeline/readline consult the map.
                None => {
                    let marker = format!("$file:{}#{}", n, self.file_seq);
                    self.file_seq += 1;
                    marker
                }
            };
            Rc::make_mut(&mut self.consts).insert(n, string_value(&p));
        }
    }

    /// Function-local constant declaration. If the initializer is
    /// const-evalable it is bound in `consts` like a package-level constant.
    /// Otherwise (e.g. `constant msb := min(arg'length, size) - 1;` in
    /// std_logic_arith — valid VHDL, ModelSim accepts it) the constant gets a
    /// runtime slot and the initializer is evaluated on every call: the
    /// lowered initializer is handed back in `pending` so the caller can
    /// prepend `slot := init;` assignments to the function body. No warning:
    /// the value is legitimately dynamic, not a degraded construct.
    pub(super) fn lower_fn_local_constant(
        &mut self,
        d: &SyntaxNode,
        slots: &mut Vec<(String, usize)>,
        locals: &mut Vec<SignalIr>,
        local_types: &mut Vec<(String, String)>,
        pending: &mut Vec<(SigId, Expr)>,
    ) {
        let kids = real_children(d);
        let Some(colon) = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        else {
            return;
        };
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        let type_mark = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name);
        let constraint = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Range);
        let eq = kids[colon + 1..]
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
        let init = match eq {
            Some(e) => kids[colon + 1 + e + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()))
                .cloned(),
            None => kids[colon + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()) && k.kind() != SyntaxKind::Name)
                .cloned(),
        };
        let env = self.consts.clone();
        let (width, signed, _, real) = type_mark
            .map(|tm| self.resolve_type(tm, constraint, d.span()))
            .unwrap_or((32, false, None, false));
        if let Some(tm) = &type_mark {
            let tn = self.text(tm).to_ascii_lowercase();
            for n in &names {
                self.const_types.insert(n.to_ascii_lowercase(), tn.clone());
                local_types.push((n.clone(), self.kw(tm)));
            }
        }
        // Inline array constraint: record the object's shape (dims +
        // directions) the same way declaration-level constants do, so
        // index/slice addressing of a local constant remaps too.
        self.record_const_shapes(type_mark, constraint, &names);
        let Some(init) = init else {
            for n in &names {
                Rc::make_mut(&mut self.consts)
                    .insert(n.to_ascii_lowercase(), Value::x(width.max(1)));
            }
            return;
        };
        let saved_str = self.str_ctx;
        self.str_ctx = type_mark.is_some_and(|tm| self.string_typed(tm));
        let ex = match type_mark {
            Some(tm) if init.kind() == SyntaxKind::Aggregate => {
                let tn = self.text(tm).to_ascii_lowercase();
                match self.types.get(&tn).cloned() {
                    Some(TypeInfo::Record { .. }) => {
                        let fields = self.record_fields_of_type(&tn);
                        if fields.is_empty() {
                            self.lower_expr(&init, &env)
                        } else {
                            self.lower_typed_record_aggregate(&init, &tn, &fields, &env)
                        }
                    }
                    Some(TypeInfo::Array { elem, .. }) => {
                        let elem = elem.max(1);
                        let (n, lo) = match constraint {
                            Some(c) => (Some(self.constraint_width(c)), {
                                self.range_low(c, &env).unwrap_or(0)
                            }),
                            None => {
                                let w = self.resolve_type(tm, None, d.span()).0;
                                self.array_agg_len(w, elem)
                            }
                        };
                        match n {
                            Some(n) if n > 0 => self
                                .lower_array_aggregate(&init, &tn, n, lo, &env)
                                .unwrap_or_else(|| self.lower_expr(&init, &env)),
                            _ => self.lower_expr(&init, &env),
                        }
                    }
                    Some(TypeInfo::Vector { .. }) => {
                        // Builtin 1-D vectors (std_ulogic_vector, bit_vector,
                        // string, unsigned): named/others aggregates place
                        // elements over the decl constraint like user array
                        // types; without this the aggregate hits the generic
                        // fallback and folds to a mis-sized X (an
                        // `(OTHERS => 'U')` don't-care byte poisoned every
                        // later record field in the fold).
                        let elem = self.array_elem_width(&tn).unwrap_or(1);
                        let (n, lo) = match &constraint {
                            Some(c) => (
                                Some(self.constraint_width(c)),
                                self.range_low(c, &env).unwrap_or(0),
                            ),
                            None => (None, 0),
                        };
                        match n {
                            Some(n) if n > 0 => self
                                .lower_array_aggregate_specs(&init, n, lo, elem, None, &env)
                                .unwrap_or_else(|| self.lower_expr(&init, &env)),
                            _ => self.lower_expr(&init, &env),
                        }
                    }
                    _ => self.lower_expr(&init, &env),
                }
            }
            _ => self.lower_expr(&init, &env),
        };
        self.str_ctx = saved_str;
        match self.ce_env(&ex, &env) {
            Some(v) => {
                for n in &names {
                    Rc::make_mut(&mut self.consts).insert(n.to_ascii_lowercase(), v.clone());
                    let status = if v.is_known() { "ok" } else { "x" };
                    self.dump_const(n, "local", d.span(), status, &v);
                }
            }
            None => {
                for n in &names {
                    let id = slots.len() as SigId;
                    slots.push((n.clone(), width.max(1)));
                    self.names.insert(n.clone(), id);
                    locals.push(SignalIr {
                        name: n.clone(),
                        width: width.max(1),
                        kind: if real { SigKind::Real } else { SigKind::Wire },
                        init: None,
                        mem: None,
                        signed,
                    });
                    // Not bound in `consts`: expression uses resolve through
                    // `names` to the runtime slot (consts are checked first in
                    // lower_expr's env), and const contexts fall back to the
                    // default width silently — the real value is computed per
                    // call.
                    pending.push((id, ex.clone()));
                    self.dump_const(n, "local", d.span(), "dynamic", &Value::x(width.max(1)));
                }
            }
        }
    }

    /// Register one protected-type method as a stub `FuncIr` (signature only,
    /// empty body) so calls `obj.method(...)` resolve at lower time.
    pub(super) fn protected_method_stub(&mut self, f: &SyntaxNode) {
        let kids = real_children(f);
        let mut name = String::new();
        let mut ret_mark: Option<SyntaxNode> = None;
        let mut param_decls: Vec<SyntaxNode> = Vec::new();
        let mut seen_return = false;
        let mut seen_begin = false;
        for k in &kids {
            match k.kind() {
                SyntaxKind::Ident if self.kw(k) == "return" => seen_return = true,
                SyntaxKind::Ident if self.kw(k) == "begin" => seen_begin = true,
                SyntaxKind::Name if !seen_return && name.is_empty() => name = self.text(k),
                SyntaxKind::Name if seen_return && !seen_begin && ret_mark.is_none() => {
                    ret_mark = Some(k.clone())
                }
                SyntaxKind::PortDecl if !seen_begin => param_decls.push(k.clone()),
                _ => {}
            }
        }
        if name.is_empty() {
            return;
        }
        let ret_width = ret_mark
            .map(|tm| self.resolve_type(&tm, None, f.span()).0)
            .unwrap_or(32);
        let mut args: Vec<(String, usize, String)> = Vec::new();
        for pd in &param_decls {
            let pk = real_children(pd);
            let colon = pk
                .iter()
                .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
            let names: Vec<String> = pk[..colon.unwrap_or(pk.len())]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect();
            let tmark = colon
                .and_then(|c| pk.get(c + 1))
                .filter(|k| k.kind() == SyntaxKind::Name);
            let w = tmark
                .map(|tm| self.resolve_type(tm, None, pd.span()).0)
                .unwrap_or(32);
            for n in names {
                args.push((
                    n,
                    w,
                    tmark
                        .as_ref()
                        .map(|tm| self.text(tm).to_ascii_lowercase())
                        .unwrap_or_default(),
                ));
            }
        }
        self.register_func(FuncIr {
            name,
            ret_width: ret_width.max(1),
            args,
            defaults: Vec::new(),
            modes: Vec::new(),
            locals: Vec::new(),
            dyn_locals: Vec::new(),
            body: Stmt::Null,
            hidden: Vec::new(),
        });
    }
}
