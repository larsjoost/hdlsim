//! Entity generic-clause lowering: generic declarations, default
//! values, dims, and override application.

use super::*;

/// Optional array dims `(low, width)` of an object, as stored in `obj_dims`.
type OptDims = Option<Vec<(i64, usize)>>;

impl<'a> Lower<'a> {
    pub(super) fn lower_generic_clause(&mut self, module: &mut ModuleIr, g: &SyntaxNode) {
        let overrides = self
            .variant
            .as_ref()
            .filter(|v| v.entity == self.cur_entity)
            .map(|v| v.overrides.clone())
            .unwrap_or_default();
        for (name, def, ty) in self.lower_generic_decls(g, &overrides) {
            module.params.push(ParamIr {
                name,
                default: def,
                ty,
            });
        }
    }

    /// Lower the `GenericDecl`s of a generic clause into `consts` and return
    /// `(name, value)` per generic; `overrides` replaces declared defaults.
    pub(super) fn lower_generic_decls(
        &mut self,
        g: &SyntaxNode,
        overrides: &HashMap<String, Value>,
    ) -> Vec<(String, Value, Option<String>)> {
        let mut out = Vec::new();
        self.register_function_generics(g);
        for d in real_children(g)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::GenericDecl)
        {
            let (names, dk, colon) = self.generic_decl_parts(&d);
            let after = &dk[colon.map_or(0, |c| c + 1)..];
            let type_mark = self.iface_type_mark(after);
            let constraint = after.iter().find(|k| k.kind() == SyntaxKind::Range);
            let eq = after
                .iter()
                .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
            let default = eq
                .and_then(|e| {
                    after[e + 1..]
                        .iter()
                        .find(|k| is_expr_node(k.kind()))
                        .cloned()
                })
                .or_else(|| {
                    after
                        .iter()
                        .find(|k| is_expr_node(k.kind()) && k.kind() != SyntaxKind::Name)
                        .cloned()
                });
            if self.is_generic_box(&dk, after) {
                for n in &names {
                    self.types.insert(n.to_ascii_lowercase(), TypeInfo::Scalar);
                }
                continue;
            }
            let span = d.span();
            let (width, signed, _, _) = match type_mark {
                Some(tm) => self.resolve_type(tm, constraint, span),
                None => (32, false, None, false),
            };
            let def = self.generic_default_value(default.as_ref(), type_mark, width);
            let _ = (width, signed);
            let gen_ty = self.generic_type_mark_name(type_mark);
            let (gen_dims, gen_dirs) =
                self.generic_dims(type_mark, constraint, default.as_ref(), &def);
            out.extend(self.register_generic_names(
                &names, &d, type_mark, &def, &gen_ty, &gen_dims, &gen_dirs, overrides,
            ));
        }
        out
    }

    /// Function/procedure generics (`function f (x : T) return T;` in a
    /// generic clause) parse as Function nodes, not GenericDecls. A generic
    /// formal subprogram is visible throughout the generic unit (LRM 10.1),
    /// so register a stub under the current scope key — calls inside the
    /// generic package body / entity architecture then resolve instead of
    /// reporting an unknown function.
    fn register_function_generics(&mut self, g: &SyntaxNode) {
        for d in real_children(g)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::Function)
        {
            if let Some(stub) = self.subprogram_stub(&d) {
                self.register_unit_func(stub);
            }
        }
    }

    /// The declared names and children of one generic declaration; `colon`
    /// splits the children (`None` = everything is the type part).
    pub(super) fn generic_decl_parts(
        &self,
        d: &SyntaxNode,
    ) -> (Vec<String>, Vec<SyntaxNode>, Option<usize>) {
        let dk = real_children(d);
        let colon = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        let names = match colon {
            Some(c) => dk[..c]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect(),
            None => dk
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect(),
        };
        (names, dk, colon)
    }

    /// A generic *type* parameter (box): `type T;` or the `T : type` form.
    pub(super) fn is_generic_box(&self, dk: &[SyntaxNode], after: &[SyntaxNode]) -> bool {
        dk.iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "type")
            || after
                .iter()
                .find(|k| k.kind() == SyntaxKind::Name)
                .is_some_and(|k| self.kw(k) == "type")
    }

    /// The generic's default: the `:= expr` const-folded with `str_ctx`
    /// armed, else `X(width)`.
    pub(super) fn generic_default_value(
        &mut self,
        default: Option<&SyntaxNode>,
        type_mark: Option<&SyntaxNode>,
        width: usize,
    ) -> Value {
        default
            .and_then(|e| {
                let saved = self.str_ctx;
                self.str_ctx = type_mark.as_ref().is_some_and(|tm| self.string_typed(tm));
                let ex = self.lower_expr(e, &HashMap::new());
                self.str_ctx = saved;
                self.ce_env(&ex, &HashMap::new())
            })
            .unwrap_or(Value::x(width.max(1)))
    }

    /// Type mark of the generic as recorded into `const_types`/`ParamIr.ty`
    /// so a use recovers its signedness: record type name, else bare name.
    pub(super) fn generic_type_mark_name(&self, type_mark: Option<&SyntaxNode>) -> Option<String> {
        let rec_ty = type_mark
            .as_ref()
            .and_then(|tm| self.as_record(&self.kw(tm)));
        rec_ty.clone().or_else(|| {
            type_mark
                .as_ref()
                .map(|tm| {
                    self.kw(tm)
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                })
                .filter(|tn| !tn.is_empty())
        })
    }

    /// Array dims of a multidimensional generic: from its own decl
    /// constraint, a constrained constant named as default, or the
    /// aggregate's shape (`'length(d)` must fold without the actual's type).
    pub(super) fn generic_dims(
        &mut self,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        default: Option<&SyntaxNode>,
        def: &Value,
    ) -> (OptDims, Option<Vec<bool>>) {
        let mut gen_dims: OptDims = None;
        let mut gen_dirs: Option<Vec<bool>> = None;
        if let (Some(tm), Some(c)) = (type_mark, constraint) {
            let tn = self
                .kw(tm)
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                self.types.get(&tn),
                Some(TypeInfo::Array { .. } | TypeInfo::Vector { .. })
            ) && !self.text(c).contains("<>")
            {
                let cd = self.constraint_dims(c);
                if !cd.is_empty() {
                    gen_dims = Some(cd);
                    gen_dirs = Some(self.constraint_dirs(c));
                }
            }
        }
        if gen_dims.is_none() {
            if let Some(d) = default {
                match d.kind() {
                    SyntaxKind::Name => {
                        let dn = self
                            .kw(d)
                            .rsplit('.')
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        gen_dims = self.obj_dims.get(&dn).cloned();
                    }
                    SyntaxKind::Aggregate => {
                        let ad = self.aggregate_dims(d);
                        if ad.len() > 1 {
                            gen_dims = Some(ad);
                        }
                    }
                    // Literal default on an unconstrained array type: the
                    // packed value carries the shape (`G_F : string := ""`
                    // folds `'length` to 0, closing file-name branches).
                    _ => gen_dims = self.dims_from_init(type_mark, Some(d), def),
                }
            }
        }
        (gen_dims, gen_dirs)
    }

    /// Register each declared generic name in `consts` with `def` (or its
    /// override), record its type/dims maps, and return `ParamIr` triples.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn register_generic_names(
        &mut self,
        names: &[String],
        d: &SyntaxNode,
        type_mark: Option<&SyntaxNode>,
        def: &Value,
        gen_ty: &Option<String>,
        gen_dims: &OptDims,
        gen_dirs: &Option<Vec<bool>>,
        overrides: &HashMap<String, Value>,
    ) -> Vec<(String, Value, Option<String>)> {
        let mut out = Vec::new();
        for n in names {
            let key = n.to_ascii_lowercase();
            let val = overrides.get(&key).cloned().unwrap_or_else(|| def.clone());
            Rc::make_mut(&mut self.consts).insert(key.clone(), val.clone());
            if !val.is_known() {
                // Insert-only marker: instance contexts re-lower the same
                // generic with a known value, and the suppression check
                // gates on the const being unknown right now, so stale
                // entries from other contexts stay harmless.
                self.per_instance_names.insert(key.clone());
            }
            let status = if val.is_known() { "ok" } else { "unset" };
            self.dump_const(n, "generic", d.span(), status, &val);
            if let Some(tn) = gen_ty {
                self.const_types.insert(key.clone(), tn.clone());
            }
            if let Some(gd) = gen_dims {
                // Default-derived dims describe the default's shape only
                // while the generic keeps it: an override may bind a
                // differently shaped actual (values carry no shape), and
                // a wrong dims entry would fold `'length(d)` to a wrong
                // number instead of X.
                if !overrides.contains_key(&key) {
                    self.obj_dims.insert(key.clone(), gd.clone());
                    if let Some(dirs) = gen_dirs {
                        self.obj_asc.insert(key.clone(), dirs.clone());
                    }
                }
            }
            if overrides.contains_key(&key) {
                self.apply_generic_override_dims(&key, type_mark, &val);
            }
            out.push((n.clone(), val, gen_ty.clone()));
        }
        out
    }

    /// An overridden generic: fold dims from the actual's packed value;
    /// an unknown-shaped actual clears any stale default-derived entry.
    pub(super) fn apply_generic_override_dims(
        &mut self,
        key: &str,
        type_mark: Option<&SyntaxNode>,
        val: &Value,
    ) {
        match self.dims_from_init(type_mark, None, val) {
            Some(dims) => {
                // Value-shape dims address MSB-first direct (see
                // `set_obj_dims_from_init`).
                self.obj_asc.insert(key.to_string(), vec![true; dims.len()]);
                self.obj_dims.insert(key.to_string(), dims);
            }
            None => {
                self.obj_dims.remove(key);
                self.obj_asc.remove(key);
            }
        }
    }
}
