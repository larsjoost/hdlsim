//! Entity port-clause lowering: port declarations, defaults, shapes.

use super::*;
use crate::vhdl_lower::attrs::constraint_ranges;

/// Vector/memory type marks whose unconstrained objects elaboration sizes.
const UNCON_VECTOR_TYPES: [&str; 5] = [
    "std_ulogic_vector",
    "std_logic_vector",
    "unsigned",
    "signed",
    "bit_vector",
];

impl<'a> Lower<'a> {
    pub(super) fn lower_port_clause(&mut self, module: &mut ModuleIr, p: &SyntaxNode) {
        for d in real_children(p)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::PortDecl)
        {
            let dk = real_children(&d);
            let (names, mode, type_mark, constraint) = self.port_decl_parts(&dk);
            let span = d.span();
            let (width, signed, mem, real) = match &type_mark {
                Some(tm) => self.resolve_type(tm, constraint.as_ref(), span),
                None => (1, false, None, false),
            };
            let width = self.mem_row_width(type_mark.as_ref(), width);
            // Port default (`:= expr` after the type mark): const-eval it into
            // the port signal's init, so an unconnected (`open`) in-port still
            // gets its default value at elaboration.
            let init_v =
                self.port_default_value(&dk, type_mark.as_ref(), constraint.as_ref(), width);
            let (dir, kind) = match mode.as_str() {
                "out" | "buffer" => (Dir::Out, SigKind::Output),
                "inout" => (Dir::Inout, SigKind::Inout),
                _ => (Dir::In, SigKind::Input),
            };
            // Real ports keep SigKind::Real: the kernel's real/integer conversion keys on the kind.
            let kind = if real { SigKind::Real } else { kind };
            for n in &names {
                let id = module.signals.len() as SigId;
                self.port_shape_maps(module, id, n, type_mark.as_ref(), constraint.as_ref(), mem);
                module.signals.push(SignalIr {
                    name: n.clone(),
                    width,
                    kind,
                    init: init_v.clone(),
                    mem,
                    signed,
                    origin: crate::ir::SignalOrigin::Normal,
                    res_fn: None,
                    dims: Vec::new(),
                });
                if let Some(d) = mem {
                    self.mems.insert(id, d);
                }
                self.sig_signed.insert(id, signed);
                self.sig_width.insert(id, width);
                self.record_obj_shape(id, type_mark.as_ref(), constraint.as_ref());
                // Block-header ports must be visible to the block body (entity
                // ports get their names map rebuilt by lower_architecture, but
                // a block header adds signals mid-body).
                self.names.insert(n.clone(), id);
                module.ports.push(PortIr {
                    name: n.clone(),
                    dir,
                    sig: id,
                });
            }
        }
    }

    /// Names, mode, type mark, and constraint of one port declaration.
    pub(super) fn port_decl_parts(
        &self,
        dk: &[SyntaxNode],
    ) -> (Vec<String>, String, Option<SyntaxNode>, Option<SyntaxNode>) {
        let mut names = Vec::new();
        let mut mode = "in".to_string();
        let mut type_mark = None;
        let mut constraint = None;
        for k in dk {
            match k.kind() {
                // Mode keywords (`in`/`out`/…) are keyword tokens (Ident),
                // not Name nodes — check them here or every port stays `in`.
                SyntaxKind::Ident => {
                    let t = self.kw(k);
                    if matches!(t.as_str(), "in" | "out" | "inout" | "buffer") {
                        mode = t;
                    }
                }
                SyntaxKind::Name => names.push(self.text(k)),
                SyntaxKind::Range if constraint.is_none() => constraint = Some(k.clone()),
                _ => {}
            }
        }
        // The type mark is the first Name child after the ':' punct
        // (skipping a `view V of` prefix).
        if let Some(pos) = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        {
            type_mark = self.iface_type_mark(&dk[pos + 1..]).cloned();
            // Port names are Name children before the ':'.
            names = dk[..pos]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect();
            // ...but the mode keyword was also before ':' and is an Ident, not a Name.
        }
        (names, mode, type_mark, constraint)
    }

    /// The port default: the first expression node after the `:=` punct
    /// pair, const-evaled (`None` when the declaration has no default).
    /// The default is the value of the expression for the formal's subtype
    /// (LRM 1076 6.5.2), so aggregates are lowered against the port's own
    /// width and type: an OTHERS default on a `(0 to 0)` port is 1 bit,
    /// not the 32-bit no-target fallback (which relocated later concat
    /// operands and silently truncated them away at narrow formals).
    pub(super) fn port_default_value(
        &mut self,
        dk: &[SyntaxNode],
        tm: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        width: usize,
    ) -> Option<Value> {
        // The parser keeps `:=` as two single-char puncts, and the default
        // may itself be a bare name (`:= G_FROM`) — anchor on the punct
        // pair; the type mark precedes it and cannot shadow it.
        dk.windows(2)
            .position(|w| {
                w[0].kind() == SyntaxKind::Punct
                    && self.text(&w[0]) == ":"
                    && w[1].kind() == SyntaxKind::Punct
                    && self.text(&w[1]) == "="
            })
            .and_then(|pos| dk[pos + 2..].iter().find(|k| is_expr_node(k.kind())))
            .and_then(|e| {
                let saved_w = self.agg_target_w;
                let ex = if e.kind() == SyntaxKind::Aggregate {
                    self.agg_target_w = Some(width);
                    // Type-driven fold (record field order; named index
                    // choices + others placed over the decl constraint) —
                    // the same dispatch signal initializers use.
                    match tm {
                        Some(tm) => {
                            self.const_agg_expr(e, tm, constraint, &self.consts.clone(), e.span())
                        }
                        None => self.lower_expr(e, &self.consts.clone()),
                    }
                } else {
                    self.lower_expr(e, &self.consts.clone())
                };
                self.agg_target_w = saved_w;
                self.ce(&ex)
            })
    }

    /// Per-signal maps for one port: unconstrained-array marking, then
    /// record/elem-record/array-dims shape maps from the type mark.
    pub(super) fn port_shape_maps(
        &mut self,
        module: &mut ModuleIr,
        id: SigId,
        name: &str,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        mem: Option<usize>,
    ) {
        if constraint.is_none()
            && (mem.is_some()
                || type_mark.as_ref().is_some_and(|tm| {
                    UNCON_VECTOR_TYPES.contains(&self.text(tm).to_ascii_lowercase().as_str())
                }))
        {
            self.uncon_ports.insert(id);
        }
        if let Some(tm) = type_mark {
            let tn = self.text(tm).to_ascii_lowercase();
            if let Some(rn) = self.as_record(&tn) {
                self.sig_rec.insert(id, rn.clone());
                if let Some(c) = constraint {
                    let mut fields = self.record_fields_of_type(&rn);
                    if !fields.is_empty() {
                        self.apply_record_field_constraints(&mut fields, c);
                        self.sig_rec_layout.insert(id, fields);
                    }
                }
                module
                    .real_ranges
                    .insert(name.to_string(), self.record_real_ranges(&rn));
            }
            if let Some(en) = self.as_elem_record_merged(&tn) {
                self.sig_elem_rec.insert(id, en);
                self.sig_arr_type.insert(id, tn.clone());
            }
            let dims = self.array_type_dims(&tn);
            if !dims.is_empty() {
                self.port_array_dims(id, name, constraint, &tn, &dims);
            } else if let Some(td) = self.type_dims.get(&tn).cloned() {
                self.sig_dims.insert(id, td);
            }
        }
    }

    /// The array-type arm of [`Self::port_shape_maps`]: record the port's
    /// per-dim (lo, size) shape — from the constraint, the type's own
    /// dims, or the type's carried range — and the array-of-array
    /// element's index shape (see the signal-decl site in
    /// `sig_array_dims`).
    fn port_array_dims(
        &mut self,
        id: SigId,
        name: &str,
        constraint: Option<&SyntaxNode>,
        tn: &str,
        dims: &[(i64, usize)],
    ) {
        if !dims.is_empty() {
            let d = match constraint {
                Some(c) => self.constraint_dims(c),
                None => dims.to_vec(),
            };
            self.sig_dims.insert(id, d);
            self.port_index_enums(id, tn, constraint);
            self.port_elem_dims(id, tn);
        } else if let Some(td) = self.type_dims.get(tn).cloned() {
            // Vector subtype carrying its own range
            // (`subtype r is slv(0 to W-1)`).
            self.sig_dims.insert(id, td);
        } else if let Some(c) = constraint {
            // Unconstrained array base with an inline object
            // constraint: the dims belong to the object (see
            // the signal-decl site for the 1-D caveat).
            if !self.text(c).contains("<>") {
                let cd = self.constraint_dims(c);
                if !cd.is_empty() {
                    self.set_sig_dims_from_constraint(id, cd, name);
                    self.port_index_enums(id, tn, constraint);
                    self.port_elem_dims(id, tn);
                }
            }
        }
    }

    /// The array type's per-dim enumeration literal lists (see the
    /// signal-decl site in `sig_array_dims`): the type's index defs, or
    /// the port's own constraint when it re-dims the object.
    fn port_index_enums(&mut self, id: SigId, tn: &str, constraint: Option<&SyntaxNode>) {
        let ie = match constraint {
            Some(c) => constraint_ranges(c)
                .iter()
                .map(|r| self.constraint_index_enum(r))
                .collect(),
            None => match self.types.get(tn) {
                Some(TypeInfo::Array { index_enums, .. }) => index_enums.clone(),
                _ => Vec::new(),
            },
        };
        if ie.iter().any(|l| !l.is_empty()) {
            self.sig_index_enums.insert(id, ie);
        }
    }

    /// The array-typed element's own index shape (array-of-array port;
    /// see the signal-decl site in `sig_array_dims`).
    fn port_elem_dims(&mut self, id: SigId, tn: &str) {
        if let Some(ed) = self.type_elem_dims.get(tn) {
            self.sig_elem_dims.insert(id, ed.clone());
        }
    }

    /// The array type's own dims under `tn`, or empty.
    fn array_type_dims(&self, tn: &str) -> Vec<(i64, usize)> {
        match self.types.get(tn) {
            Some(TypeInfo::Array { dims, .. }) => dims.clone(),
            _ => Vec::new(),
        }
    }
}
