//! Signal-declaration lowering: shared parse/resolve shape, per-name
//! registration with record/array/protected bookkeeping. Split out of
//! `decls.rs` to keep every function at its standards baseline.

use super::*;
use crate::vhdl_lower::attrs::constraint_ranges;
use crate::vhdl_lower::types::MultiDimObject;

mod default_composite;
mod default_init;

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
    total_width: usize,
    /// Full per-group dims of a multi-group index constraint
    /// (`mat_t(0 TO 2)(0 TO 1)`): overrides the first-group-only dims
    /// `sig_array_dims` derives from `constraint`.
    dims: Option<Vec<(i64, usize)>>,
}

/// Resolved object shape of one signal declaration: the row width (one
/// memory word per multi-group element), signedness, memory depth, real
/// marker, the aggregate-init total, and the multi-group dims.
struct ObjectShape {
    width: usize,
    signed: bool,
    mem: Option<usize>,
    real: bool,
    total_width: usize,
    dims: Option<Vec<(i64, usize)>>,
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
            return self.err(d.span(), "malformed signal declaration");
        };
        let (names, type_mark, constraint, init) = self.split_signal_decl(&kids, colon);
        let multi = self.multigroup_object(&kids, colon, type_mark.as_ref());
        let type_name = type_mark
            .as_ref()
            .map(|tm| self.text(tm).to_ascii_lowercase());
        let ObjectShape {
            width,
            signed,
            mem,
            real,
            total_width,
            dims: multi_dims,
        } = self.signal_shape(
            type_mark.as_ref(),
            constraint.as_ref(),
            d.span(),
            multi.as_ref(),
        );
        let kind = if real { SigKind::Real } else { SigKind::Wire };
        let init = self.signal_init_or_default(
            init,
            total_width,
            type_mark.as_ref(),
            constraint.as_ref(),
            width,
            mem,
        );
        let shape = SigShape {
            width,
            signed,
            mem,
            kind,
            init,
            type_name,
            type_mark: type_mark.as_ref(),
            constraint: constraint.as_ref(),
            total_width,
            dims: multi_dims,
        };
        for n in &names {
            self.register_signal(module, n, &shape);
        }
    }

    /// The multi-group index constraint of the declaration, resolved when
    /// more than one sibling Range group is present (`mat_t(0 TO 2)(0 TO 1)`):
    /// one Range node per element-type level, and `split_signal_decl` keeps
    /// only the first, so the full chain is recovered here. The scan stops
    /// at the `=` so an initializer's own ranges never join the constraint.
    fn multigroup_object(
        &mut self,
        kids: &[SyntaxNode],
        colon: usize,
        type_mark: Option<&SyntaxNode>,
    ) -> Option<MultiDimObject> {
        let decl_end = kids[colon + 1..]
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=")
            .map(|p| colon + 1 + p)
            .unwrap_or(kids.len());
        let groups: Vec<SyntaxNode> = kids[colon + 1..decl_end]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Range)
            .cloned()
            .collect();
        if groups.len() <= 1 {
            return None;
        }
        type_mark.and_then(|tm| self.resolve_multidim_object(tm, &groups))
    }

    /// Object shape of one signal declaration: resolved type width,
    /// signedness, memory depth, real marker, the aggregate-init total, and
    /// the multi-group dims. The multi-group override is applied after the
    /// `mem_row_width` flattening: the object stores one word per innermost
    /// element, so both the row width and the flattened total come from the
    /// resolved chain.
    fn signal_shape(
        &mut self,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        span: Span,
        multi: Option<&MultiDimObject>,
    ) -> ObjectShape {
        let (width, signed, mem, real) = match type_mark {
            Some(tm) => self.resolve_type(tm, constraint, span),
            None => (1, false, None, false),
        };
        // Aggregate inits need the flattened total (replicate count =
        // total / element width); the shape keeps the row width.
        let total_width = width;
        let width = self.mem_row_width(type_mark, width);
        let Some(md) = multi else {
            return ObjectShape {
                width,
                signed,
                mem,
                real,
                total_width,
                dims: None,
            };
        };
        ObjectShape {
            width: md.elem_w,
            signed,
            mem: Some(md.mem),
            real,
            total_width: md.elem_w * md.mem,
            dims: Some(md.dims.clone()),
        }
    }

    /// The `:=` initializer when present, else the subtype's left-value
    /// default.
    fn signal_init_or_default(
        &mut self,
        init: Option<SyntaxNode>,
        total_width: usize,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        width: usize,
        mem: Option<usize>,
    ) -> Option<Value> {
        self.signal_init(init, total_width, type_mark, constraint)
            .or_else(|| {
                // No explicit initializer: LRM 1076 §14.4.2 — the object takes
                // its subtype's left value. Booleans store as 1-bit values
                // (V0 = FALSE), so their left value is 0; other scalars keep
                // the X default ('U' for std_ulogic, its left value); the
                // integer class takes its left bound (see the arm below).
                self.lrm_default_init(type_mark, constraint, width, mem)
            })
    }

    /// Lower the `:=` initializer: an aggregate is lowered with the
    /// target's width so an `(others => x)` replicate covers the whole
    /// object (`count = width / element width` — see `agg_target_w`;
    /// widening this from string-typed targets fixed array-of-vector
    /// inits like `(others => C_UNKNOWN)`), then const-folded.
    /// The declarative parts of one signal declaration: names, type mark,
    /// range constraint, and the `:=` initializer node.
    fn split_signal_decl(
        &self,
        kids: &[SyntaxNode],
        colon: usize,
    ) -> (
        Vec<String>,
        Option<SyntaxNode>,
        Option<SyntaxNode>,
        Option<SyntaxNode>,
    ) {
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        let type_mark = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .cloned();
        let constraint = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Range)
            .cloned();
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
        (names, type_mark, constraint, init)
    }

    fn signal_init(
        &mut self,
        init: Option<SyntaxNode>,
        width: usize,
        tm: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
    ) -> Option<Value> {
        init.and_then(|e| {
            let saved_w = self.agg_target_w;
            let ex = if e.kind() == SyntaxKind::Aggregate {
                self.agg_target_w = Some(width);
                // Type-driven fold (record field order; named index
                // choices + others placed over the decl constraint) — the
                // same dispatch constants use. The generic path replicates
                // `others` across the whole width and drops index choices,
                // so `(0 => '1', others => '0')` initialized all-'0'.
                match tm {
                    Some(tm) => {
                        self.const_agg_expr(&e, tm, constraint, &self.consts.clone(), e.span())
                    }
                    None => self.lower_expr(&e, &self.consts.clone()),
                }
            } else {
                self.lower_expr(&e, &self.consts.clone())
            };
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
        // Inside a generate the module-signal name carries the gen_path
        // prefix (same as instances): the elaborator joins flat signal
        // names from it, and a bare name would make every iteration's
        // block-local signal one shared signal.
        let module_name = self.module_sig_name(n);
        let res_fn = s
            .type_name
            .as_ref()
            .and_then(|tn| self.subtype_resfn.get(tn).cloned());
        module.signals.push(SignalIr {
            name: module_name.clone(),
            width: s.width,
            kind: s.kind,
            init: s.init.clone(),
            mem: s.mem,
            signed: s.signed,
            origin: crate::ir::SignalOrigin::Normal,
            res_fn,
            // `record_obj_shape` above writes the per-dim shape into
            // `sig_dims`; `Lower::store_sig_dims` copies it here at the
            // module's snapshot point (single write site, snapshot-ordered).
            dims: Vec::new(),
        });
        if let Some(d) = s.mem {
            self.mems.insert(id, d);
        }
        self.sig_signed.insert(id, s.signed);
        self.sig_width.insert(id, s.width);
        self.record_obj_shape(id, s.type_mark, s.constraint);
        if let Some(tn) = &s.type_name {
            self.register_signal_type_shape(module, id, n, tn, &module_name, s);
        }
        self.names.insert(n.to_string(), id);
    }

    /// Type-shape bookkeeping of one registered signal: record selects,
    /// array element types, real-field ranges, dims, protected objects.
    fn register_signal_type_shape(
        &mut self,
        module: &mut ModuleIr,
        id: SigId,
        n: &str,
        tn: &str,
        module_name: &str,
        s: &SigShape,
    ) {
        if let Some(rn) = self.as_record(tn) {
            self.sig_rec.insert(id, rn.clone());
            module
                .real_ranges
                .insert(module_name.to_string(), self.record_real_ranges(&rn));
        }
        // Array: remember the element record type for
        // `arr(i).field` selects (arrays of records), and the
        // dims from the signal's own constraint if present, else
        // from the array type declaration.
        if let Some(en) = self.as_elem_record_merged(tn) {
            self.register_array_elem_real_ranges(module, module_name, &en, s.total_width);
            self.sig_elem_rec.insert(id, en);
            self.sig_arr_type.insert(id, tn.to_string());
        } else if let Some(en) = self.as_elem_array(tn) {
            // Array-of-arrays root: the structural chain walker steps
            // to the row type after the first index.
            self.sig_arr_type.insert(id, tn.to_string());
            self.sig_elem_arr.insert(id, en);
            // A two-level composite of records stores whole record
            // elements (one memory row = one record), so the innermost
            // element record's real-field ranges ride on the signal —
            // word reads/slices (`m(1)(0).v`) stay real-marked.
            if let Some(rec) = self.innermost_elem_record(tn) {
                self.register_array_elem_real_ranges(module, module_name, &rec, s.total_width);
            }
        } else if let Some(&(elo, easc, eew)) = self.type_elem_asc.get(tn) {
            // Array of a constrained builtin vector: the element's own
            // direction rides here (`as_elem_array` only matches
            // array-of-array types), for memory-element slice remaps.
            self.sig_elem_asc.insert(id, (elo, easc, eew));
        }
        self.sig_array_dims(id, n, tn, s.constraint);
        // A multi-group constraint's full dims override the first-group
        // dims `sig_array_dims` derived.
        if let Some(d) = &s.dims {
            self.set_sig_dims_from_constraint(id, d.clone(), n);
        }
        self.sig_prot_object(module, id, n, tn);
    }

    /// Per-element real-field ranges for an array-of-records signal:
    /// `arr(i).real_field` selects a 64-bit slice out of element i's
    /// record — register every element's real-field bit ranges
    /// (absolute, in the flat blob) so the runtime's `sel_real_len`
    /// can match them.
    fn register_array_elem_real_ranges(
        &self,
        module: &mut ModuleIr,
        module_name: &str,
        elem_rec: &str,
        total_width: usize,
    ) {
        let elem_rr = self.record_real_ranges(elem_rec);
        if elem_rr.is_empty() {
            return;
        }
        let elem_w = self
            .record_fields_of_type(elem_rec)
            .iter()
            .map(|f| f.2)
            .sum::<usize>()
            .max(1);
        let n_elem = total_width.max(1) / elem_w;
        let mut rr = Vec::with_capacity(elem_rr.len() * n_elem);
        for i in 0..n_elem {
            let base = i * elem_w;
            for &(lo, hi) in &elem_rr {
                rr.push((base as u32 + lo, base as u32 + hi));
            }
        }
        module.real_ranges.insert(module_name.to_string(), rr);
    }

    /// Create the module-level runtime slot backing a constant whose
    /// initializer only evaluates at runtime (a design-function call):
    /// a plain-named signal registered exactly like a signal declaration,
    /// so every bookkeeping path (mems, dims, record selects, realness)
    /// treats it like the array/record object it holds. Returns the slot
    /// id, or `None` when the name is taken (caller keeps the X binding).
    pub(in crate::vhdl_lower) fn register_runtime_const_slot(
        &mut self,
        module: &mut ModuleIr,
        n: &str,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> Option<SigId> {
        if self.names.contains_key(n) || self.names.keys().any(|k| k.eq_ignore_ascii_case(n)) {
            return None;
        }
        let (width, signed, mem, real) = match type_mark {
            Some(tm) => self.resolve_type(tm, constraint, span),
            None => (1, false, None, false),
        };
        let total_width = width;
        let width = self.mem_row_width(type_mark, width);
        let shape = SigShape {
            width,
            signed,
            mem,
            kind: if real { SigKind::Real } else { SigKind::Wire },
            init: None,
            type_name: type_mark.map(|tm| self.text(tm).to_ascii_lowercase()),
            type_mark,
            constraint,
            total_width,
            dims: None,
        };
        let id = module.signals.len() as SigId;
        self.register_signal(module, n, &shape);
        Some(id)
    }

    /// Dim bookkeeping of an array-typed signal: the object's own
    /// constraint wins, else the type declaration's dims; an unconstrained
    /// array base with an inline object constraint records the dims on the
    /// object; a vector subtype carrying its own range keeps it.
    fn sig_array_dims(&mut self, id: SigId, n: &str, tn: &str, constraint: Option<&SyntaxNode>) {
        if let Some((dims, index_enums)) = match self.types.get(tn) {
            Some(TypeInfo::Array {
                dims, index_enums, ..
            }) => Some((dims.clone(), index_enums.clone())),
            _ => None,
        } {
            if !dims.is_empty() {
                let d = match constraint {
                    Some(c) => self.constraint_dims(c),
                    None => dims.clone(),
                };
                self.sig_dims.insert(id, d);
                // Enum-indexed dims: the literal lists ride the recorded
                // dims — from the object's own constraint when it re-dims
                // the object, else the type's index defs (see
                // `TypeInfo::Array::index_enums`).
                let ie = match constraint {
                    Some(c) => constraint_ranges(c)
                        .iter()
                        .map(|r| self.constraint_index_enum(r))
                        .collect(),
                    None => index_enums.clone(),
                };
                if ie.iter().any(|l| !l.is_empty()) {
                    self.sig_index_enums.insert(id, ie);
                }
                // An array-of-array (mem) signal: the element's own index
                // shape rides `type_elem_dims` (recorded at the element's
                // type/constraint) — elaboration needs it to bridge a
                // port bound to a mem-word element.
                if let Some(ed) = self.type_elem_dims.get(tn) {
                    self.sig_elem_dims.insert(id, ed.clone());
                }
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
                        // Enum-indexed dims: the type's index defs carry
                        // the literal lists even when the base records no
                        // dims (see the type-dims arm above).
                        if let Some(TypeInfo::Array { index_enums, .. }) = self.types.get(tn) {
                            if index_enums.iter().any(|l| !l.is_empty()) {
                                self.sig_index_enums.insert(id, index_enums.clone());
                            }
                        }
                        // Array-of-array signal: the element's index
                        // shape (see the type-dims arm above).
                        if let Some(ed) = self.type_elem_dims.get(tn) {
                            self.sig_elem_dims.insert(id, ed.clone());
                        }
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
                label: String::new(),
                origin: format!("init protected object {n}"),
                gen_scope: self.gen_path.join("."),
                initial: false,
            });
        }
    }
}
