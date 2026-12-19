//! Array type-declaration lowering: `type t is array (range) of elem;` —
//! the index dims, the element mark's width (widened by an inline element
//! constraint), and the element's own (lo, asc, ew) constraint recorded for
//! element-slice addressing. Split out of `decl.rs` to keep every function
//! at its standards baseline.

use super::*;
use crate::vhdl_lower::attrs::constraint_ranges;

/// The element resolved from an array type declaration: the element mark,
/// its constraint-widened width, its own direction/low constraint and
/// element width, and the constraint's dims.
struct ArrayElem {
    width: usize,
    name: Option<String>,
    asc: Option<(i64, bool, usize)>,
    dims: Vec<(i64, usize)>,
}

impl<'a> Lower<'a> {
    /// Array type `type t is array (range) of elem;`.
    /// An array type declaration's index dims: unconstrained (`natural
    /// range <>`) reports no dims, since the object's constraint or the
    /// folded value sizes it — `constraint_dims` would report a (0, 1)
    /// unknown-sentinel dim, which materialized constants would take as a
    /// real 1-element constraint. The declaration's index-range count is
    /// kept as `decl_ndims` — subprogram formals of the type allocate one
    /// hidden (lo, n) slot pair per dimension.
    fn array_index_dims(&mut self, range: Option<&SyntaxNode>) -> (bool, usize, Vec<(i64, usize)>) {
        let unconstrained = range.map(|r| self.text(r).contains("<>")).unwrap_or(true);
        let ndims = range
            .map(|r| constraint_ranges(r).len())
            .filter(|&n| n > 0)
            .unwrap_or(1);
        let dims = if unconstrained {
            Vec::new()
        } else {
            range.map(|r| self.constraint_dims(r)).unwrap_or_default()
        };
        (unconstrained, ndims, dims)
    }

    /// Per-index-dim enumeration literal lists of the type's index defs
    /// (see [`Self::lower_array_type`]): a mark resolving to an enum
    /// contributes its literals, any other index def is a numeric dim.
    fn array_index_enums(&mut self, range: Option<&SyntaxNode>) -> Vec<Vec<String>> {
        range
            .map(|r| {
                constraint_ranges(r)
                    .iter()
                    .map(|rd| self.constraint_index_enum(rd))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(in crate::vhdl_lower) fn lower_array_type(
        &mut self,
        d: &SyntaxNode,
        kids: &[SyntaxNode],
        name: &str,
    ) -> bool {
        if !kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "array")
        {
            return false;
        }
        let range = kids.iter().find(|k| k.kind() == SyntaxKind::Range);
        let elem = self.array_elem_mark_width(d, kids);
        // An unconstrained index (`array (natural range <>) of ...`) has
        // no dims: the object's constraint or the folded value sizes it
        // (see `array_index_dims`).
        let (_, decl_ndims, dims) = self.array_index_dims(range);
        // Per-index-dim enumeration literal lists, aligned with the
        // index-def order: an enum-mark index def (`array (unit_k) of
        // …`) indexes by the enum's literals — the watch element lines
        // render the literal, not the flat position.
        let index_enums = self.array_index_enums(range);
        let depth = if dims.is_empty() {
            range.map(|r| self.constraint_width(r)).unwrap_or(1).max(1)
        } else {
            dims.iter().map(|d| d.1).product::<usize>().max(1)
        };
        // A single concrete range records its direction for element/slice
        // addressing on objects declared without a constraint of their own;
        // multi-dimensional and unconstrained index constraints keep `None`.
        let asc = if dims.len() == 1 {
            range.and_then(|r| self.constraint_ascending(r))
        } else {
            None
        };
        let ndims = if dims.is_empty() {
            decl_ndims
        } else {
            dims.len()
        };
        // The element's own constraint (lo, asc, ew): slices over the
        // array's memory elements index the element's value, whose layout
        // follows the element's direction (`arr(i)(a to b)` on
        // `array (natural range <>) of std_ulogic_vector(0 to W-1)`).
        if let Some((elo, easc, eew)) = elem.asc {
            self.type_elem_asc
                .insert(name.to_string(), (elo, easc, eew));
        }
        // A constrained element's full dims: a fully-indexed element
        // select (`arr(5)`) presents the row's own index space to a
        // callee (`get(arr(5), 0)` folds `'range(2)` on the row type).
        if !elem.dims.is_empty() {
            self.type_elem_dims
                .insert(name.to_string(), elem.dims.clone());
        }
        self.types.insert(
            name.to_string(),
            TypeInfo::Array {
                elem: elem.width,
                depth,
                dims,
                index_enums,
                ndims,
                elem_name: elem.name,
                asc,
            },
        );
        true
    }

    /// Resolve an array type's element: the element mark (the last `Name`
    /// child), its optional inline constraint (`... of
    /// std_logic_vector(31 downto 0)`), and the resolved element width —
    /// which a constrained element mark widens by the constraint's element
    /// count (`of ph_arr_t(0 TO 2)`: 75 × 3 = 225). Without the widening a
    /// two-dimensional array-of-arrays collapses each row to one element
    /// and every second-dim read misses the storage.
    fn array_elem_mark_width(&mut self, d: &SyntaxNode, kids: &[SyntaxNode]) -> ArrayElem {
        let elem_pos = kids.iter().rposition(|k| k.kind() == SyntaxKind::Name);
        let elem = elem_pos.map(|i| kids[i].clone());
        let elem_constraint = elem_pos.and_then(|i| {
            kids.iter()
                .skip(i + 1)
                .find(|k| k.kind() == SyntaxKind::Range)
        });
        let elem_name = elem.as_ref().map(|e| self.text(e).to_ascii_lowercase());
        let elem_dims = elem_constraint
            .as_ref()
            .map(|c| self.constraint_dims(c))
            .unwrap_or_default();
        let (ew, _, edepth, _) = match elem {
            Some(e) => self.resolve_type(&e, elem_constraint, d.span()),
            None => (8, false, None, false),
        };
        let ew = match (elem_constraint.is_some(), edepth) {
            (true, Some(n)) => ew * n.max(1),
            _ => ew,
        };
        // The element constraint's direction and low bound; the element's
        // own element width comes from its resolved type mark (`string`
        // characters are 8 bits, plain vectors 1).
        let elem_asc = elem_constraint.as_ref().and_then(|c| {
            let asc = self.constraint_ascending(c)?;
            let lo = self.range_bound_low(c, asc).unwrap_or(0);
            let eew = elem_name
                .as_deref()
                .and_then(|en| self.array_elem_width(en))
                .unwrap_or(1);
            Some((lo, asc, eew.max(1)))
        });
        ArrayElem {
            width: ew,
            name: elem_name,
            asc: elem_asc,
            dims: elem_dims,
        }
    }
}
