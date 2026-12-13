//! LRM default initial values for declared objects: the subtype's
//! left-value default (record, boolean, enum, integer, and array arms),
//! its integer-left-bound helper, and the record-flat default. Split out
//! of `signal.rs` to keep every module at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// The LRM left-value default of an un-initialized signal: boolean
    /// scalars are FALSE; a record builds a flat value with FALSE in its
    /// boolean fields and X elsewhere (a record field of another scalar
    /// type keeps the X default — only boolean's left value is
    /// representable without changing the field's encoding); an array
    /// replicates its element's default across the depth (`init_mems`
    /// slices the full init value into per-element words).
    pub(crate) fn lrm_default_init(
        &mut self,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        width: usize,
        mem: Option<usize>,
    ) -> Option<Value> {
        let tn = type_mark.map(|tm| self.kw(tm).to_ascii_lowercase())?;
        if let Some(rec) = self.as_record(&tn) {
            let r = self.record_default_init(&rec, width, 16);
            return r;
        }
        if self.bool_types.contains(&tn) {
            return Some(Value::from_u64(width.max(1), 0));
        }
        // LRM 14.4.2: an enumeration type's default value is its leftmost
        // literal — position 0 (all-zero bits of the declared width).
        // std_logic/bit/char lower as metabits/ASCII, not `Enum`, so they
        // keep their existing defaults.
        if matches!(self.types.get(&tn), Some(TypeInfo::Enum(_))) {
            return Some(Value::from_u64(width.max(1), 0));
        }
        // LRM 14.4.2: an integer object without an initializer takes its
        // subtype's left bound — integers have no metavalue, and an X
        // default poisons every `idx <= idx + 1` counter (X+1 stays X, so
        // the checker's index_out_i never advanced). `natural`/`positive`
        // are the predefined subtypes; a `range A to/downto B` constraint
        // re-declares the left bound as A (written first, either
        // direction); plain `integer` falls to integer'LEFT.
        if matches!(self.types.get(&tn), Some(TypeInfo::Integer { .. })) {
            let left = constraint
                .and_then(|c| self.integer_left_bound(c))
                .unwrap_or(match tn.as_str() {
                    "natural" => 0,
                    "positive" => 1,
                    _ => i32::MIN as i64,
                });
            return Some(Value::from_u64(width.max(1), (left as i32) as u32 as u64));
        }
        let Some(TypeInfo::Array {
            elem_name: Some(elem_name),
            ..
        }) = self.types.get(&tn)
        else {
            return None;
        };
        let en = elem_name.to_ascii_lowercase();
        let elem_def = if let Some(rec) = self.as_record(&en) {
            self.record_default_init(&rec, width, 16)
        } else if self.bool_types.contains(&en) {
            Some(Value::from_u64(width.max(1), 0))
        } else {
            None
        }?;
        let w = width.max(1);
        let mut bits = Vec::with_capacity(w * mem.unwrap_or(1).max(1));
        for _ in 0..mem.unwrap_or(1).max(1) {
            for p in 0..w {
                bits.push(elem_def.bit(p));
            }
        }
        Some(Value::from_bits(bits))
    }

    /// Left bound of an integer subtype's range constraint as written
    /// (`range A to B` and `A downto B` both have left bound A — LRM 3.1):
    /// the LRM 14.4.2 default-init bound. `None` when the constraint is not
    /// a static two-bound range.
    fn integer_left_bound(&mut self, c: &SyntaxNode) -> Option<i64> {
        let r = if c.kind() == SyntaxKind::Range {
            c.clone()
        } else {
            real_children(c)
                .into_iter()
                .find(|k| k.kind() == SyntaxKind::Range)?
        };
        let expr = real_children(&r)
            .into_iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|k| self.lower_expr(&k, &HashMap::new()))?;
        self.ce_env(&expr, &HashMap::new())?.to_i64()
    }

    /// Flat default of a record signal: FALSE bits in boolean (or nested
    /// record containing boolean) fields, X elsewhere. Field offsets come
    /// from the record layout (first field = MSB, `record_fields_of_type`).
    /// `depth` bounds recursion: a record type that (indirectly) contains
    /// itself — reachable through access types and subtype chains — must
    /// fall back to X instead of overflowing the stack. A field whose
    /// layout exceeds the record's width is inconsistent bookkeeping; skip
    /// it (its bits stay X) rather than index out of bounds.
    fn record_default_init(&self, rec: &str, width: usize, depth: u32) -> Option<Value> {
        if depth == 0 {
            return None;
        }
        let fields = self.record_fields_of_type(rec);
        if fields.is_empty() {
            return None;
        }
        let mut bits = vec![VX; width.max(1)];
        for (fname, lsb, fw) in fields {
            if lsb + fw > width {
                continue;
            }
            let Some(fty) = self.rec_field_ty.get(&(rec.to_string(), fname.clone())) else {
                continue;
            };
            if self.bool_types.contains(fty) {
                for b in 0..fw {
                    bits[lsb + b] = V0;
                }
            } else if matches!(self.types.get(fty), Some(TypeInfo::Enum(_))) {
                // LRM 14.4.2: an enum record field's default is its
                // leftmost literal (position 0) in the field's slice.
                for b in 0..fw {
                    bits[lsb + b] = V0;
                }
            } else if let Some(nested) = self.as_record(fty) {
                if let Some(nv) = self.record_default_init(&nested, fw, depth - 1) {
                    for b in 0..fw {
                        bits[lsb + b] = nv.bit(b);
                    }
                }
            }
        }
        Some(Value::from_bits(bits))
    }
}
