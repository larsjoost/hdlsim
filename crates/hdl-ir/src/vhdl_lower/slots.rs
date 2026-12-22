//! Subprogram slot-space scope: the per-call slot-id machinery.
//!
//! Slot ids alias the flat-signal id space — module signals can hold the
//! same ids — so a subprogram's entries must not leak into the enclosing
//! scope after its body lowers. This module installs a subprogram's slot
//! space (`install_fn_slots`) and owns the saved-state guards restored at
//! exit: the per-slot shape/record snapshot (`SlotShapeSave`) and the
//! enclosing `fn_formals` set (`FnSlotScope`), plus the per-call mutable
//! collections threaded through declarative-item and body lowering
//! (`FnLocalDecls`).
//!
//! Extracted from subprogram.rs (pure move, no logic changes).

use super::*;
use hdl_syntax::expect_invariant;

/// Per-call mutable collections threaded through a subprogram's
/// declarative-item and body lowering: the slot list (name, width), the
/// lowered locals, their declared type marks, and the two per-call queues
/// (dynamic-width locals re-folded by const-eval; constant initializers
/// prepended to the body).
pub(in crate::vhdl_lower) struct FnLocalDecls {
    pub(super) slots: Vec<(String, usize)>,
    pub(super) locals: Vec<SignalIr>,
    pub(super) local_types: Vec<(String, String)>,
    /// Real-field bit ranges of record-typed locals: (slot id, ranges) —
    /// the runtime decodes those slices of the local's frame slot as
    /// IEEE-754 (see `FuncIr.local_real_ranges`).
    pub(super) local_real_ranges: Vec<(SigId, Vec<(u32, u32)>)>,
    pub(super) dyn_locals: Vec<(SigId, Expr)>,
    pub(super) pending_const_inits: Vec<(SigId, Expr)>,
    /// Dynamic fn-local constants (name → slot id, initializer): their
    /// slots only get values from body-prepended assignments, so a
    /// dynamic-width local whose constraint reads one (`variable v :
    /// signed(cr - 1 downto 0)` off `constant cr := arg'length - 1`)
    /// substitutes the initializer into its recorded width expression —
    /// the frame-build fold runs before any body statement.
    pub(super) dyn_const_inits: HashMap<SigId, Expr>,
}

impl FnLocalDecls {
    /// Empty declaration state for a freshly installed slot space; the
    /// vectors fill in as the declarative-item walk registers items.
    pub(super) fn new(slots: Vec<(String, usize)>, locals: Vec<SignalIr>) -> Self {
        Self {
            slots,
            locals,
            local_types: Vec::new(),
            local_real_ranges: Vec::new(),
            pending_const_inits: Vec::new(),
            dyn_locals: Vec::new(),
            dyn_const_inits: HashMap::new(),
        }
    }
}

/// Saved outer-scope state from installing a subprogram's slot space:
/// the per-slot shape/record maps, the enclosing `fn_formals` set, and the
/// enclosing `formal_dyn` map. All are restored together at exit — the
/// shapes restore must run after the return-width fixups, which still read
/// the function's own slot mappings.
pub(super) struct FnSlotScope {
    saved_shapes: SlotShapeSave,
    saved_formals: std::collections::HashSet<SigId>,
    saved_formal_dyn: HashMap<SigId, (SigId, SigId)>,
    saved_formal_dims: HashMap<SigId, Vec<(SigId, SigId)>>,
    saved_fn_local_dims: HashMap<SigId, Vec<(Expr, Expr)>>,
    saved_formal_ty_name: HashMap<String, String>,
}

impl FnSlotScope {
    pub(super) fn restore(self, lx: &mut Lower<'_>) {
        self.saved_shapes.restore(lx);
        lx.fn_formals = self.saved_formals;
        lx.formal_dyn = self.saved_formal_dyn;
        lx.formal_dims = self.saved_formal_dims;
        lx.fn_local_dims = self.saved_fn_local_dims;
        lx.formal_ty_name = self.saved_formal_ty_name;
        lx.fn_open_slot_lens.pop();
    }
}

/// A subprogram's installed slot space: the slot list (name, width) with the
/// hidden shape slots between the formals and the locals, the hidden slots
/// as frame-local signal entries (they ride at the front of `FuncIr.locals`
/// so the flat slot list keeps one entry per SigId), the per-formal shape
/// records, and the exit guard.
pub(super) struct FnSpace {
    pub(super) slots: Vec<(String, usize)>,
    pub(super) hidden_sigs: Vec<SignalIr>,
    pub(super) hidden: Vec<FormalShape>,
    pub(super) guard: FnSlotScope,
}

/// Entry-state snapshot of the per-slot shape and record maps for the slot
/// ids a subprogram is about to register. Captured at entry, dropped for
/// the new slots, restored exactly at exit. The record maps
/// (`rec`/`elem_rec`/`prot`) are captured here too: nothing between the
/// capture point and their original later capture site mutates them, so one
/// snapshot is behavior-identical to the previous split capture.
struct SlotShapeSave {
    len: usize,
    elem: HashMap<SigId, Option<usize>>,
    asc: HashMap<SigId, Option<(i64, bool)>>,
    dynw: HashMap<SigId, Option<Expr>>,
    dims: HashMap<SigId, Option<Vec<(i64, usize)>>>,
    rec: HashMap<SigId, Option<String>>,
    elem_rec: HashMap<SigId, Option<String>>,
    arr_rec: HashMap<SigId, Option<String>>,
    prot: HashMap<SigId, Option<String>>,
    signed: HashMap<SigId, Option<bool>>,
    width: HashMap<SigId, Option<usize>>,
}

fn capture_map<T: Clone>(map: &HashMap<SigId, T>) -> HashMap<SigId, Option<T>> {
    map.iter().map(|(id, v)| (*id, Some(v.clone()))).collect()
}

fn restore_map<T: Clone>(map: &mut HashMap<SigId, T>, saved: HashMap<SigId, Option<T>>) {
    // Full-snapshot restore: entries the scope ADDED (keys absent from the
    // snapshot) must be removed, not just pre-existing keys put back. A
    // subprogram's locals allocate slot ids beyond the entry-time formal
    // count, and those ids collide with design-signal ids in the same
    // module — a leaked `sig_rec` for a function-local record made the
    // later signal at the same id dispatch its operators to the local's
    // type mark.
    let added: Vec<SigId> = map
        .keys()
        .copied()
        .filter(|id| !saved.contains_key(id))
        .collect();
    for id in added {
        map.remove(&id);
    }
    for (id, v) in saved {
        match v {
            Some(v) => {
                map.insert(id, v);
            }
            None => {
                map.remove(&id);
            }
        }
    }
}

impl SlotShapeSave {
    fn capture(lx: &Lower<'_>, len: usize) -> Self {
        Self {
            len,
            elem: capture_map(&lx.sig_elem),
            asc: capture_map(&lx.sig_asc),
            dynw: capture_map(&lx.sig_dynw),
            dims: capture_map(&lx.sig_dims),
            rec: capture_map(&lx.sig_rec),
            elem_rec: capture_map(&lx.sig_elem_rec),
            arr_rec: capture_map(&lx.sig_arr_type),
            prot: capture_map(&lx.sig_prot),
            signed: capture_map(&lx.sig_signed),
            width: capture_map(&lx.sig_width),
        }
    }

    /// Drop the shape entries under the subprogram's slot ids so a stale
    /// entry from a previously lowered subprogram cannot mis-address this
    /// one's slices or fold its attributes from another function's object.
    /// `record_obj_shape` re-adds what this subprogram's objects have.
    fn drop_entries(&self, lx: &mut Lower<'_>) {
        for i in 0..self.len {
            let id = i as SigId;
            lx.sig_asc.remove(&id);
            lx.sig_elem.remove(&id);
            lx.sig_dynw.remove(&id);
            lx.sig_dims.remove(&id);
        }
    }

    fn restore(self, lx: &mut Lower<'_>) {
        restore_map(&mut lx.sig_elem, self.elem);
        restore_map(&mut lx.sig_asc, self.asc);
        restore_map(&mut lx.sig_dynw, self.dynw);
        restore_map(&mut lx.sig_dims, self.dims);
        restore_map(&mut lx.sig_rec, self.rec);
        restore_map(&mut lx.sig_elem_rec, self.elem_rec);
        restore_map(&mut lx.sig_arr_type, self.arr_rec);
        restore_map(&mut lx.sig_prot, self.prot);
        restore_map(&mut lx.sig_signed, self.signed);
        restore_map(&mut lx.sig_width, self.width);
    }
}

impl<'a> Lower<'a> {
    /// Whether a formal is shape-bound: its type mark resolves to a 1-D
    /// vector type (`string`, `std_logic_vector`, …) or an unconstrained
    /// array-of-vector type (`rem_n_array_t`, …) and its constraint is
    /// absent or a box (`<>`) — the formal takes the actual's index range
    /// (LRM 1076 §5.2.1) and addresses through hidden shape slots. A
    /// constrained formal keeps its declared range (static remap).
    fn formal_shape_bound(
        &self,
        tmark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
    ) -> bool {
        let Some(tm) = tmark else {
            return false;
        };
        let tn = self
            .kw(tm)
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        // Only a formal whose index range is not statically known is
        // shape-bound: an explicit `<>` constraint on the formal, or —
        // with no constraint of its own — an unconstrained array type
        // mark (its TypeInfo records no dims). A constrained array type
        // mark or an index-constrained formal carries its own dims: its
        // element addressing lowers statically from `record_obj_shape`,
        // exactly like a variable of the same type; routing it through
        // hidden shape slots made every call without a statically-known
        // actual shape (an inline aggregate, a constant, a caller local)
        // fall to the (0, descending) fallback and mis-address.
        match self.types.get(&tn) {
            Some(TypeInfo::Array { dims, .. }) => match constraint {
                Some(c) => self.text(c).contains("<>"),
                None => dims.is_empty(),
            },
            Some(TypeInfo::Vector { .. }) => constraint.is_none_or(|c| self.text(c).contains("<>")),
            _ => false,
        }
    }

    /// Allocate the hidden shape slots for a subprogram's shape-bound
    /// formals: two 32-bit slots (low bound, direction) per formal, named
    /// with a `$` prefix user identifiers cannot contain, appended to
    /// `slots` (their ids follow the formals') and returned alongside the
    /// per-formal shape records and the frame-local signal entries. The
    /// fallback binding mirrors `record_obj_shape`'s convention: `string`
    /// formals address (1, ascending) — the kernel's string convention —
    /// everything else (0, descending), which is the raw bit addressing
    /// the lowerer emitted before shape binding existed.
    /// The shared shape slots for one shape-bound formal: `$(lo)` and
    /// `$(asc)`, 32-bit runtime bounds bound at the call site.
    fn alloc_shape_slots(slots: &mut Vec<(String, usize)>, n: &str) -> (SigId, SigId) {
        let lo = slots.len() as SigId;
        slots.push((format!("${n}_lo"), 32));
        let asc = slots.len() as SigId;
        slots.push((format!("${n}_asc"), 32));
        (lo, asc)
    }

    /// Dimension count of an array-typed formal's type mark: declared dims
    /// for a constrained type, the recorded rank for an unconstrained one.
    fn formal_type_ndims(&self, tmark: Option<&SyntaxNode>) -> usize {
        tmark
            .and_then(|tm| {
                let tn = self
                    .kw(tm)
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match self.types.get(&tn) {
                    Some(TypeInfo::Array { ndims, dims, .. }) => {
                        Some(if dims.is_empty() { *ndims } else { dims.len() })
                    }
                    _ => None,
                }
            })
            .unwrap_or(1)
    }

    /// The (lo, size) slot pairs for one shape-bound formal: dim 0's lo
    /// reuses the shared shape slot; every other dimension gets its own
    /// pair. A 1-D formal allocates only the size slot (element addressing
    /// needs no fold).
    fn alloc_dim_slots(
        slots: &mut Vec<(String, usize)>,
        n: &str,
        lo: SigId,
        ndims: usize,
    ) -> Vec<(SigId, SigId)> {
        let mut dims = Vec::with_capacity(ndims);
        dims.push((lo, slots.len() as SigId));
        slots.push((format!("${n}_n0"), 32));
        for d in 1..ndims {
            let lod = slots.len() as SigId;
            slots.push((format!("${n}_lo{d}"), 32));
            let nd = slots.len() as SigId;
            slots.push((format!("${n}_n{d}"), 32));
            dims.push((lod, nd));
        }
        dims
    }

    fn push_hidden_sig(hidden_sigs: &mut Vec<SignalIr>, nm: String) {
        hidden_sigs.push(SignalIr {
            name: nm,
            width: 32,
            kind: SigKind::Wire,
            init: None,
            mem: None,
            signed: false,
            origin: crate::ir::SignalOrigin::Normal,
            res_fn: None,
            dims: Vec::new(),
        });
    }

    fn alloc_hidden_shape_slots(
        &mut self,
        slots: &mut Vec<(String, usize)>,
        arg_shapes: &[(String, Option<SyntaxNode>, Option<SyntaxNode>)],
    ) -> (Vec<FormalShape>, Vec<SignalIr>) {
        let mut hidden: Vec<FormalShape> = Vec::new();
        let mut hidden_sigs: Vec<SignalIr> = Vec::new();
        for (n, tmark, constraint) in arg_shapes {
            let Some(&formal) = self.names.get(n) else {
                continue;
            };
            if !self.formal_shape_bound(tmark.as_ref(), constraint.as_ref()) {
                continue;
            }
            let tn = tmark.as_ref().map(|tm| {
                self.kw(tm)
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
            });
            let (fb_lo, fb_asc) = if tn.as_deref() == Some("string") {
                (1, true)
            } else {
                (0, false)
            };
            let (lo, asc) = Self::alloc_shape_slots(slots, n);
            // Per-dimension (lo, size) slots for the multi-dimensional
            // flat fold — see `alloc_dim_slots`.
            let ndims = self.formal_type_ndims(tmark.as_ref());
            let dims = Self::alloc_dim_slots(slots, n, lo, ndims);
            // `formal` is the 0-based argument position (the id `formal` is
            // the slot id, slot 0 being the return value): binds key by it
            // and the call sites index their argument lists with it.
            hidden.push(FormalShape {
                formal: formal as usize - 1,
                lo,
                asc,
                dims,
                fb_lo,
                fb_asc,
            });
            self.formal_dyn.insert(formal, (lo, asc));
            let last = expect_invariant!(hidden.last(), "just pushed");
            self.formal_dims.insert(formal, last.dims.clone());
            for (nm, _) in [(format!("${n}_lo"), lo), (format!("${n}_asc"), asc)] {
                Self::push_hidden_sig(&mut hidden_sigs, nm);
            }
            // Every dim slot id needs its frame-local entry too (one
            // SignalIr per SigId); dim 0's lo is the shared slot above.
            for (d, (lod, nd)) in last.dims.iter().enumerate() {
                let mut pair = vec![(format!("${n}_n{d}"), *nd)];
                if d > 0 {
                    pair.insert(0, (format!("${n}_lo{d}"), *lod));
                }
                for (nm, _) in pair {
                    Self::push_hidden_sig(&mut hidden_sigs, nm);
                }
            }
        }
        (hidden, hidden_sigs)
    }

    /// Install a subprogram's slot space: push the enclosing `names` map
    /// onto `names_stack`, build the slots (slot 0 = return value, then the
    /// formals — installed first so function-local constants can reference
    /// parameters: `constant pos : time := ifelse(T >= 0 ns, T, -T);`),
    /// mark the formals in `fn_formals` (they are sized by the call's
    /// actuals), allocate two hidden 32-bit shape slots per shape-bound
    /// formal between the formals and the locals (the body's element/slice
    /// addressing remaps through them; the frame carries them as init-less
    /// locals entries so every SigId keeps one slot), drop stale per-slot
    /// shape entries from a previously lowered subprogram (slot ids alias
    /// across subprograms), and record this subprogram's object shapes and
    /// record/protected mappings.
    pub(super) fn install_fn_slots(
        &mut self,
        name: &str,
        ret_width: usize,
        args: &[(String, usize, String)],
        arg_types: &[(String, String)],
        arg_shapes: &[(String, Option<SyntaxNode>, Option<SyntaxNode>)],
    ) -> FnSpace {
        let saved_names = std::mem::take(&mut self.names);
        self.names_stack.push(saved_names);
        let mut slots: Vec<(String, usize)> = vec![(name.to_string(), ret_width.max(1))];
        slots.extend(args.iter().map(|(n, w, _)| (n.clone(), *w)));
        self.names = slots
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.clone(), i as SigId))
            .collect();
        let saved_formals = std::mem::take(&mut self.fn_formals);
        self.fn_formals = (1..slots.len()).map(|i| i as SigId).collect();
        let saved_formal_dyn = std::mem::take(&mut self.formal_dyn);
        let saved_formal_dims = std::mem::take(&mut self.formal_dims);
        let saved_fn_local_dims = std::mem::take(&mut self.fn_local_dims);
        let saved_formal_ty_name = std::mem::take(&mut self.formal_ty_name);
        for (n, _, ty) in args {
            self.formal_ty_name.insert(n.clone(), ty.clone());
        }
        // Capture the pre-call shape/record state and clear the shape
        // entries under this subprogram's slot ids — a stale entry would
        // mis-address this one's slices and fold its attributes from another
        // function's object. `record_obj_shape` re-adds what this
        // subprogram's objects have; the exit restore is the guard's.
        // This must precede the slot-width install below: the slot ids
        // alias declared signals (id 0 is both a flat signal and the
        // return slot), and a capture after the install would snapshot the
        // slot widths as the outer state, permanently clobbering the real
        // objects' widths for every later slice/attribute in the scope.
        let saved_shapes = SlotShapeSave::capture(self, slots.len());
        saved_shapes.drop_entries(self);
        // Slot widths must be visible to the width estimator
        // (`expr_width_est` reads `sig_width`): without an entry an
        // unconstrained formal falls back to 32, and a `pre & acc` return
        // estimate sums two fallbacks into an oversized return slot whose
        // zero padding then leaks into string comparisons.
        for (i, (_, w)) in slots.iter().enumerate() {
            self.sig_width.insert(i as SigId, *w);
        }
        let (hidden, hidden_sigs) = self.alloc_hidden_shape_slots(&mut slots, arg_shapes);
        // Publish this scope's slot extent so a nested subprogram's
        // stale-entry drop never touches ids this scope owns (its formals
        // and so-far-declared locals are live in the nested body). The
        // guard pops it at exit.
        self.fn_open_slot_lens.push(slots.len());
        for (n, tmark, constraint) in arg_shapes {
            if let Some(&id) = self.names.get(n) {
                self.record_obj_shape(id, tmark.as_ref(), constraint.as_ref());
                // An integer formal holds two's-complement values: record
                // its declared signedness so ordered compares in the body
                // mark both operands (`if arg < 0` must see -1, not
                // 4294967295) — `expr_is_signed` consults this map, the
                // same rule declared objects follow.
                if let Some(tm) = tmark {
                    let (_, signed, _, _) = self.resolve_type(tm, constraint.as_ref(), tm.span());
                    self.sig_signed.insert(id, signed);
                }
            }
        }
        // Record-typed parameters: remember the record type so `arg.field`
        // resolves even in declarative-item initializers (constants), which
        // are lowered after this. Slot ids are per-function, so entries left
        // by a previously lowered function must be dropped first — a formal
        // whose type is not a record/array-of-records would otherwise
        // inherit the stale record of an earlier function's same-numbered
        // slot. The entry-state capture and exit reset are the guard's.
        self.map_slot_records(&slots, arg_types);
        let guard = FnSlotScope {
            saved_shapes,
            saved_formals,
            saved_formal_dyn,
            saved_formal_dims,
            saved_fn_local_dims,
            saved_formal_ty_name,
        };
        FnSpace {
            slots,
            hidden_sigs,
            hidden,
            guard,
        }
    }
}
