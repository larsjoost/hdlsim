//! LRM default initial values for declared objects: the dispatch over
//! the subtype's left-value default (record, scalar, and array arms).
//! The composite defaults (record-flat, array-replicate, and the scalar
//! left-value families, with the range left-bound helpers) live in
//! `default_composite.rs`.

use super::*;

impl<'a> Lower<'a> {
    /// The LRM left-value default of an un-initialized signal: the
    /// record-flat default for records, the scalar left-value families
    /// (`default_composite::scalar_default_init`) for scalars, and the
    /// element default replicated across the depth for arrays.
    pub(crate) fn lrm_default_init(
        &mut self,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        width: usize,
        mem: Option<usize>,
    ) -> Option<Value> {
        let tn = type_mark.map(|tm| self.kw(tm).to_ascii_lowercase())?;
        if let Some(rec) = self.as_record(&tn) {
            return self.record_default_init(&rec, width, 16);
        }
        if let Some(v) = self.scalar_default_init(&tn, width, constraint) {
            return Some(v);
        }
        let Some(TypeInfo::Array {
            elem_name: Some(elem_name),
            ..
        }) = self.types.get(&tn)
        else {
            return None;
        };
        self.array_default_init(elem_name, width, mem)
    }
}
