//! Slot-record maps for subprogram formals and locals: which record /
//! array-of-record / protected type each slot id presents to the body's
//! name resolution. Split out of `subprogram.rs` to keep the module at its
//! standards baseline.

use super::*;

impl<'a> Lower<'a> {
    pub(in crate::vhdl_lower) fn map_slot_records(
        &mut self,
        slots: &[(String, usize)],
        types: &[(String, String)],
    ) {
        // Slot ids alias across subprograms: drop whatever a previously
        // lowered function recorded at this index before inserting this
        // slot's own type, so a scalar slot never inherits another
        // function's record type (a stale entry made every operator on
        // the variable lower as a user-overload call). Ids an OPEN
        // enclosing scope owns are live, not stale — a nested subprogram's
        // body references the enclosing formals/locals (`outer.field`), so
        // their registrations must survive this drop.
        let enclosing_max = self
            .fn_open_slot_lens
            .iter()
            .rev()
            .skip(1)
            .max()
            .copied()
            .unwrap_or(0);
        for (i, (n, _)) in slots.iter().enumerate() {
            let id = i as SigId;
            if (id as usize) >= enclosing_max {
                self.sig_rec.remove(&id);
                self.sig_elem_rec.remove(&id);
                self.sig_arr_type.remove(&id);
                self.sig_prot.remove(&id);
            }
            let tn = types
                .iter()
                .find(|(an, _)| an == n)
                .map(|(_, tn)| tn.clone());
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
}
