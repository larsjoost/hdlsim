//! Composite LRM default values: the record-flat, array-element, and
//! scalar left-value families behind the `lrm_default_init` dispatch,
//! with the range left-bound helpers. Split out of `default_init.rs` to
//! keep every module at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Default value of a scalar object by its left-value family:
    /// metabit scalars, boolean, real, enum, and integer. `None` when the
    /// mark has no representable left value here (the caller keeps the X
    /// default).
    pub(super) fn scalar_default_init(
        &mut self,
        tn: &str,
        width: usize,
        constraint: Option<&SyntaxNode>,
    ) -> Option<Value> {
        // LRM 14.4.2: bit's left value is '0'; std_ulogic/std_logic's left
        // value is 'U'. These scalars lower as metabits (no Enum literals),
        // so name them here. Subtype marks with another name keep the X
        // default (no base-name map reaches this far).
        match tn {
            "bit" => return Some(Value::from_bits(vec![V0; width.max(1)])),
            "std_ulogic" | "std_logic" => {
                return Some(Value::from_bits(vec![VU; width.max(1)]));
            }
            _ => {}
        }
        if self.bool_types.contains(tn) {
            return Some(Value::from_u64(width.max(1), 0));
        }
        // LRM 14.4.2: a real object without an initializer takes its
        // subtype's left bound — plain `real` is -1.0e308 (std.standard's
        // range left); a `range A to/downto B` constraint re-declares the
        // left bound as A (written first, either direction).
        if matches!(self.types.get(tn), Some(TypeInfo::Real)) {
            let left = constraint
                .and_then(|c| self.real_left_bound(c))
                .unwrap_or(-1.0e308);
            return Some(Value::from_f64(left));
        }
        // LRM 14.4.2: an enumeration type's default value is its leftmost
        // literal — position 0 (all-zero bits of the declared width).
        // std_logic/bit/char lower as metabits/ASCII, not `Enum`, so they
        // keep their existing defaults.
        if matches!(self.types.get(tn), Some(TypeInfo::Enum(_))) {
            return Some(Value::from_u64(width.max(1), 0));
        }
        // LRM 14.4.2: an integer object without an initializer takes its
        // subtype's left bound — integers have no metavalue, and an X
        // default poisons every `idx <= idx + 1` counter (X+1 stays X, so
        // the checker's index_out_i never advanced). `natural`/`positive`
        // are the predefined subtypes; a `range A to/downto B` constraint
        // re-declares the left bound as A (written first, either
        // direction); plain `integer` falls to integer'LEFT.
        if matches!(self.types.get(tn), Some(TypeInfo::Integer { .. })) {
            let left = constraint
                .and_then(|c| self.integer_left_bound(c))
                .unwrap_or(match tn {
                    "natural" => 0,
                    "positive" => 1,
                    _ => i32::MIN as i64,
                });
            return Some(Value::from_u64(width.max(1), (left as i32) as u32 as u64));
        }
        None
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

    /// Left bound of a real subtype's range constraint (same left-value rule
    /// as `integer_left_bound`, folded as a float). `None` when the
    /// constraint is not a static two-bound range.
    fn real_left_bound(&mut self, c: &SyntaxNode) -> Option<f64> {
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
        self.ce_env(&expr, &HashMap::new())?.to_f64()
    }

    /// Flat default of an array signal: the element's left-value default
    /// replicated across the depth (`init_mems` slices the full init
    /// value into per-element words). Only the left-value families that
    /// the flat representation can express participate (record, boolean,
    /// real, metabit scalars — enum/integer elements keep the X default,
    /// as before).
    pub(super) fn array_default_init(
        &self,
        elem_name: &str,
        width: usize,
        mem: Option<usize>,
    ) -> Option<Value> {
        let en = elem_name.to_ascii_lowercase();
        let elem_def = if let Some(rec) = self.as_record(&en) {
            self.record_default_init(&rec, width, 16)
        } else if self.bool_types.contains(&en) {
            Some(Value::from_u64(width.max(1), 0))
        } else if matches!(self.types.get(&en), Some(TypeInfo::Real)) {
            Some(Value::from_f64(-1.0e308))
        } else {
            match en.as_str() {
                "bit" => Some(Value::from_bits(vec![V0; width.max(1)])),
                "std_ulogic" | "std_logic" => Some(Value::from_bits(vec![VU; width.max(1)])),
                _ => None,
            }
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

    /// Flat default of a record signal: FALSE bits in boolean (or nested
    /// record containing boolean) fields, X elsewhere. Field offsets come
    /// from the record layout (first field = MSB, `record_fields_of_type`).
    /// `depth` bounds recursion: a record type that (indirectly) contains
    /// itself — reachable through access types and subtype chains — must
    /// fall back to X instead of overflowing the stack. A field whose
    /// layout exceeds the record's width is inconsistent bookkeeping; skip
    /// it (its bits stay X) rather than index out of bounds.
    pub(super) fn record_default_init(&self, rec: &str, width: usize, depth: u32) -> Option<Value> {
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
            let v = if self.bool_types.contains(fty) {
                Some(Value::from_u64(fw.max(1), 0))
            } else if let Some(nested) = self.as_record(fty) {
                self.record_default_init(&nested, fw, depth - 1)
            } else {
                self.field_left_value(fty, fw)
            };
            if let Some(v) = v {
                for b in 0..fw {
                    bits[lsb + b] = v.bit(b);
                }
            }
        }
        Some(Value::from_bits(bits))
    }

    /// Left-value default of one record field by family: an enum field's
    /// default is its leftmost literal (position 0); a real field takes
    /// real'LEFT (-1.0e308, its 64 bits carry the IEEE-754 pattern — the
    /// sim decodes real fields via real_ranges); an integer field takes
    /// its subtype's left bound (the mark names the predefined subtype);
    /// the metabit scalars name their left values directly. `None` leaves
    /// the field's bits X.
    fn field_left_value(&self, fty: &str, fw: usize) -> Option<Value> {
        if matches!(self.types.get(fty), Some(TypeInfo::Enum(_))) {
            return Some(Value::from_u64(fw.max(1), 0));
        }
        if matches!(self.types.get(fty), Some(TypeInfo::Real)) {
            return Some(Value::from_f64(-1.0e308));
        }
        if matches!(self.types.get(fty), Some(TypeInfo::Integer { .. })) {
            let left = match fty {
                "natural" => 0i64,
                "positive" => 1,
                _ => i32::MIN as i64,
            };
            return Some(Value::from_u64(fw.max(1), (left as i32) as u32 as u64));
        }
        match fty {
            "bit" => Some(Value::from_bits(vec![V0; fw.max(1)])),
            "std_ulogic" | "std_logic" => Some(Value::from_bits(vec![VU; fw.max(1)])),
            _ => None,
        }
    }
}
