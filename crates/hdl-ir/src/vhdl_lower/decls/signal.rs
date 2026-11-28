//! Signal-declaration lowering: shared parse/resolve shape, per-name
//! registration with record/array/protected bookkeeping. Split out of
//! `decls.rs` to keep every function at its standards baseline.

use super::*;

/// Resolved shape of one signal declaration, shared by every declared name.
struct SigShape<'m> {
    width: usize,
    signed: bool,
    mem: Option<usize>,
    kind: SigKind,
    init: Option<Value>,
    type_name: Option<String>,
    type_mark: Option<&'m SyntaxNode>,
    constraint: Option<&'m SyntaxNode>,
}

impl<'a> Lower<'a> {
    pub(in crate::vhdl_lower) fn lower_signal_decl(
        &mut self,
        module: &mut ModuleIr,
        d: &SyntaxNode,
    ) {
        let kids = real_children(d);
        let colon = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        let Some(colon) = colon else {
            self.err(d.span(), "malformed signal declaration");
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
        // The initializer follows `:=`; it may be a bare name (a constant or
        // a parameterless function call — `SIGNAL w : natural := C_WIDTH;`),
        // so look past the `=` rather than skipping Name nodes (same pattern
        // as `lower_constant_decl`).
        let init = kids[colon + 1..]
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=")
            .and_then(|e| {
                kids[colon + 1 + e + 1..]
                    .iter()
                    .find(|k| is_expr_node(k.kind()))
                    .cloned()
            });
        let span = d.span();
        let type_name = type_mark.map(|tm| self.text(tm).to_ascii_lowercase());
        let (width, signed, mem, real) = match type_mark {
            Some(tm) => self.resolve_type(tm, constraint, span),
            None => (1, false, None, false),
        };
        let width = self.mem_row_width(type_mark, width);
        let kind = if real { SigKind::Real } else { SigKind::Wire };
        let init = self.signal_init(init, type_mark, width);
        let shape = SigShape {
            width,
            signed,
            mem,
            kind,
            init,
            type_name,
            type_mark,
            constraint,
        };
        for n in &names {
            self.register_signal(module, n, &shape);
        }
    }

    /// Lower the `:=` initializer: a string-typed aggregate is lowered with
    /// the target's width so an `(others => ' ')` replicate covers the whole
    /// object (see `agg_target_w`), then const-folded.
    fn signal_init(
        &mut self,
        init: Option<SyntaxNode>,
        type_mark: Option<&SyntaxNode>,
        width: usize,
    ) -> Option<Value> {
        init.and_then(|e| {
            let saved_w = self.agg_target_w;
            if e.kind() == SyntaxKind::Aggregate
                && type_mark.is_some_and(|tm| self.string_typed(tm))
            {
                self.agg_target_w = Some(width);
            }
            let ex = self.lower_expr(&e, &self.consts.clone());
            self.agg_target_w = saved_w;
            self.ce(&ex)
        })
    }

    /// Register one declared name: skip same-scope duplicates, push the
    /// signal, and install the record / array / protected bookkeeping.
    fn register_signal(&mut self, module: &mut ModuleIr, n: &str, s: &SigShape) {
        // Duplicate declaration in the SAME scope: keep the first
        // registration. A declaration in an INNER scope (block, process)
        // must shadow, not collide — the name is registered in the fresh
        // scope map (see `lower_scoped`), so only `self.names` counts
        // here; the enclosing scopes on `names_stack` are irrelevant.
        let dup =
            self.names.contains_key(n) || self.names.keys().any(|k| k.eq_ignore_ascii_case(n));
        if dup {
            return;
        }
        let id = module.signals.len() as SigId;
        module.signals.push(SignalIr {
            name: n.to_string(),
            width: s.width,
            kind: s.kind,
            init: s.init.clone(),
            mem: s.mem,
            signed: s.signed,
        });
        if let Some(d) = s.mem {
            self.mems.insert(id, d);
        }
        self.sig_signed.insert(id, s.signed);
        self.sig_width.insert(id, s.width);
        self.record_obj_shape(id, s.type_mark, s.constraint);
        if let Some(tn) = &s.type_name {
            if let Some(rn) = self.as_record(tn) {
                self.sig_rec.insert(id, rn.clone());
                module
                    .real_ranges
                    .insert(n.to_string(), self.record_real_ranges(&rn));
            }
            // Array: remember the element record type for
            // `arr(i).field` selects (arrays of records), and the
            // dims from the signal's own constraint if present, else
            // from the array type declaration.
            if let Some(en) = self.as_elem_record(tn) {
                self.sig_elem_rec.insert(id, en);
            }
            self.sig_array_dims(id, n, tn, s.constraint);
            self.sig_prot_object(module, id, n, tn);
        }
        self.names.insert(n.to_string(), id);
    }

    /// Dim bookkeeping of an array-typed signal: the object's own
    /// constraint wins, else the type declaration's dims; an unconstrained
    /// array base with an inline object constraint records the dims on the
    /// object; a vector subtype carrying its own range keeps it.
    fn sig_array_dims(&mut self, id: SigId, n: &str, tn: &str, constraint: Option<&SyntaxNode>) {
        if let Some(TypeInfo::Array { dims, .. }) = self.types.get(tn) {
            if !dims.is_empty() {
                let d = match constraint {
                    Some(c) => self.constraint_dims(c),
                    None => dims.clone(),
                };
                self.sig_dims.insert(id, d);
            } else if let Some(td) = self.type_dims.get(tn).cloned() {
                self.sig_dims.insert(id, td);
            } else if let Some(c) = constraint {
                // Unconstrained array base with an inline object
                // constraint (`signal m : matrix_t(0 to 2, 0 to 4)`):
                // the dims belong to the object, not the type —
                // `'length(d)`-style attributes and `m(i, j)` flat
                // indexes must see them. 1-D objects keep the
                // existing mems/width handling.
                if !self.text(c).contains("<>") {
                    let cd = self.constraint_dims(c);
                    if !cd.is_empty() {
                        self.set_sig_dims_from_constraint(id, cd, n);
                    }
                }
            }
        } else if let Some(td) = self.type_dims.get(tn).cloned() {
            // Vector subtype carrying its own range.
            self.sig_dims.insert(id, td);
        }
    }

    /// Protected-type object: the signal holds a 64-bit handle.
    /// Remember the type for member selects even when the type
    /// comes from a use'd package (no local body); allocate +
    /// initialize only for locally declared types (ctor exists).
    fn sig_prot_object(&mut self, module: &mut ModuleIr, id: SigId, n: &str, tn: &str) {
        if self.prot_types.contains_key(tn) || matches!(self.types.get(tn), Some(TypeInfo::Handle))
        {
            self.sig_prot.insert(id, tn.to_string());
        }
        if self.prot_types.contains_key(tn) {
            module.processes.push(ProcessIr {
                kind: ProcKind::Initial,
                sens: Sens::List(Vec::new()),
                body: Stmt::SysCall {
                    name: format!("$new::{}", tn),
                    args: vec![Expr::Sig(id)],
                    shapes: Vec::new(),
                },
                origin: format!("init protected object {n}"),
                gen_scope: self.gen_path.join("."),
                initial: false,
            });
        }
    }
}
