//! Slot-record maps for subprogram formals and locals: which record /
//! array-of-record / protected type each slot id presents to the body's
//! name resolution. Split out of `subprogram.rs` to keep the module at its
//! standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Drop the record/array/protected type marks one slot id carries:
    /// slot ids alias across subprograms, so a previously lowered
    /// function's entry at this id must not leak onto a new slot (a stale
    /// record mark made every operator on the slot lower as a
    /// user-overload call). Ids an OPEN enclosing scope owns are live, not
    /// stale — a nested subprogram's body references the enclosing
    /// formals/locals (`outer.field`), so their registrations survive.
    pub(in crate::vhdl_lower) fn drop_slot_type_marks(&mut self, id: SigId) {
        let enclosing_max = self
            .fn_open_slot_lens
            .iter()
            .rev()
            .skip(1)
            .max()
            .copied()
            .unwrap_or(0);
        if (id as usize) < enclosing_max {
            return;
        }
        self.sig_rec.remove(&id);
        self.sig_elem_rec.remove(&id);
        self.sig_arr_type.remove(&id);
        self.sig_prot.remove(&id);
    }

    pub(in crate::vhdl_lower) fn map_slot_records(
        &mut self,
        slots: &[(String, usize)],
        types: &[(String, String)],
    ) {
        // Slot ids alias across subprograms: drop whatever a previously
        // lowered function recorded at each index before inserting this
        // slot's own type, so a scalar slot never inherits another
        // function's record type (a stale entry made every operator on
        // the variable lower as a user-overload call).
        for (i, (n, _)) in slots.iter().enumerate() {
            let id = i as SigId;
            let tn = types
                .iter()
                .find(|(an, _)| an == n)
                .map(|(_, tn)| tn.clone());
            self.drop_slot_type_marks(id);
            if let Some(tn) = tn {
                if let Some(rn) = self.as_record(&tn) {
                    self.sig_rec.insert(i as SigId, rn);
                }
                if let Some(en) = self.as_elem_record(&tn) {
                    self.sig_elem_rec.insert(i as SigId, en);
                    self.sig_arr_type.insert(i as SigId, tn.clone());
                }
                // Protected-type object local: member selects placeholder.
                if matches!(self.types.get(&tn), Some(TypeInfo::Handle)) {
                    self.sig_prot.insert(i as SigId, tn.clone());
                }
            }
        }
    }

    /// Declare-time record/array/protected typing for one subprogram-local
    /// slot. The `map_slot_records` pass runs only after the whole
    /// declarative part, but a later declarative item can already select
    /// fields of an earlier local (`constant k : integer := rec.f;`), so
    /// the type maps must exist while that part is still lowering. Same
    /// drop-then-insert discipline as the pass: ids alias across
    /// subprograms, so a previously lowered function's entry at this id
    /// must not leak.
    pub(in crate::vhdl_lower) fn map_slot_records_one(&mut self, id: SigId, tn: &str) {
        self.sig_rec.remove(&id);
        self.sig_elem_rec.remove(&id);
        self.sig_arr_type.remove(&id);
        self.sig_prot.remove(&id);
        if let Some(rn) = self.as_record(tn) {
            self.sig_rec.insert(id, rn);
        }
        if let Some(en) = self.as_elem_record(tn) {
            self.sig_elem_rec.insert(id, en);
            self.sig_arr_type.insert(id, tn.to_ascii_lowercase());
        }
        // Protected-type object local: member selects placeholder.
        if matches!(self.types.get(tn), Some(TypeInfo::Handle)) {
            self.sig_prot.insert(id, tn.to_ascii_lowercase());
        }
    }
}
