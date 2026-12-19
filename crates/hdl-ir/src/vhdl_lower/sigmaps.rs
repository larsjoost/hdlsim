//! Per-module signal metadata snapshot: the maps an architecture inherits
//! from its entity (widths, dims, arith classes, entity-declarative
//! constants, types, and aliases), captured at entity-lowering end and
//! installed while lowering the architecture. `SigId` is relative to one
//! module.

use super::*;

/// Per-module signal metadata (`SigId` is relative to one module).
#[derive(Default, Clone)]
pub struct SigMaps {
    pub(super) mems: HashMap<SigId, usize>,
    pub(super) sig_signed: HashMap<SigId, bool>,
    /// Type marks whose left value is FALSE (see [`Lower::bool_types`]).
    pub(super) bool_types: std::collections::HashSet<String>,
    /// [`ObjClass`] per signal — see [`ObjClass`].
    pub(super) sig_class: HashMap<SigId, ObjClass>,
    /// std_logic_arith was use-visible when the entity was lowered — its
    /// mixed comparisons wrap the integer operand (numeric_std extends).
    pub(super) arith: bool,
    pub(super) sig_rec: HashMap<SigId, String>,
    pub(super) sig_rec_layout: HashMap<SigId, Vec<(String, usize, usize)>>,
    pub(super) sig_elem_rec: HashMap<SigId, String>,
    pub(super) sig_elem_arr: HashMap<SigId, String>,
    pub(super) sig_arr_type: HashMap<SigId, String>,
    pub(super) sig_width: HashMap<SigId, usize>,
    pub(super) sig_dims: HashMap<SigId, Vec<(i64, usize)>>,
    /// Element index shape of array-of-array signals (see
    /// [`Lower::sig_elem_dims`]), snapshotted with the entity's maps.
    pub(super) sig_elem_dims: HashMap<SigId, Vec<(i64, usize)>>,
    /// Per-dim enumeration literal lists of enum-indexed array signals
    /// (see [`Lower::sig_index_enums`]), snapshotted with the entity's maps.
    pub(super) sig_index_enums: HashMap<SigId, Vec<Vec<String>>>,
    pub(super) sig_asc: HashMap<SigId, (i64, bool)>,
    /// Element width in bits for multi-bit-element vectors (`string`: 8) —
    /// see [`Lower::sig_elem`]. Mirrored with the entity's other signal maps
    /// so an architecture addresses entity-declared strings correctly.
    pub(super) sig_elem: HashMap<SigId, usize>,
    pub(super) uncon_ports: std::collections::HashSet<SigId>,
    /// Constants and types declared in the entity's declarative part — an
    /// architecture sees them (the entity's declarative region encompasses
    /// its architectures, LRM 1076 §1.2).
    pub(super) consts: HashMap<String, Value>,
    pub(super) types: HashMap<String, TypeInfo>,
    /// `obj_dims` recorded in the entity's declarative part (generic and
    /// constant shapes) — the architecture consults them for
    /// `'length`-family folds on those names.
    pub(super) obj_dims: ObjDims,
    /// `obj_asc` of the entity declarative part (see [`Lower::obj_asc`]).
    pub(super) obj_asc: HashMap<String, Vec<bool>>,
    /// Aliases (and their record types) declared in the entity's declarative
    /// part — visible in its architectures too. `SigId`s are module-relative
    /// and the architecture reuses the entity module's signal table, so the
    /// ids need no remapping.
    pub(super) aliases: HashMap<String, Expr>,
    pub(super) alias_rec: HashMap<String, String>,
}

impl SigMaps {
    /// JSON view of the diagnosis-relevant lower-side maps: widths, array
    /// dims, memory depths, ascending flags, unconstrained ports, and the
    /// entity-declarative constants. Types and aliases are omitted (not
    /// dim-related); this feeds `hdlsim ir --dump-maps`.
    pub fn debug_json(&self) -> serde_json::Value {
        serde_json::json!({
            "sig_width": self.sig_width,
            "sig_dims": self.sig_dims,
            "sig_elem_dims": self.sig_elem_dims,
            "sig_index_enums": self.sig_index_enums,
            "mems": self.mems,
            "sig_asc": self.sig_asc,
            "sig_signed": self.sig_signed,
            "sig_class": self.sig_class,
            "uncon_ports": self.uncon_ports,
            "consts": self.consts,
        })
    }
}

impl<'a> Lower<'a> {
    /// Copy the lowering's static per-dim shapes onto the module's signal
    /// records: elaboration propagates them onto the flat signals, where
    /// the runtime dim-shape reads (`SigAttr` `dimK_lo`/`dimK_count`) for
    /// shape-unknown call actuals answer. Called at the same point the
    /// per-signal maps are snapshotted, before they clear.
    pub(in crate::vhdl_lower) fn store_sig_dims(&self, module: &mut ModuleIr) {
        for (id, dims) in &self.sig_dims {
            if let Some(s) = module.signals.get_mut(*id as usize) {
                s.dims = dims.clone();
            }
        }
        // Array-of-array signals: the element's own index shape, for the
        // elaboration port bridge (see `ModuleIr::elem_dims`).
        for (id, dims) in &self.sig_elem_dims {
            if let Some(s) = module.signals.get(*id as usize) {
                module.elem_dims.insert(s.name.clone(), dims.clone());
            }
        }
        // Enum-indexed array signals: the per-dim literal lists, for the
        // watch element lines (see `Flat::index_enums`).
        for (id, lits) in &self.sig_index_enums {
            if let Some(s) = module.signals.get(*id as usize) {
                module.index_enums.insert(s.name.clone(), lits.clone());
            }
        }
    }
}

/// Static type info for a VHDL type mark.
#[derive(Clone, Debug, PartialEq)]
pub enum TypeInfo {
    /// Scalar 1-bit (std_logic, bit, boolean).
    Scalar,
    /// Vector (std_logic_vector/unsigned/signed/bit_vector); the width comes
    /// from the constraint at the declaration site.
    Vector { signed: bool },
    /// 32-bit integer (natural/positive unsigned).
    Integer { signed: bool },
    /// Physical type (std.standard `time`/`delay_length` and user
    /// `range ... units` declarations): 64-bit base-unit value. Physical
    /// ranges reach ±2^63 base units and sim time is femtoseconds, which
    /// needs all 64 bits past ~4.3 us (`$now` is already 64-bit) — 32-bit
    /// storage silently truncated every assigned `now` past that point.
    Physical,
    /// 64-bit IEEE-754 real.
    Real,
    /// 8-bit char.
    Char,
    /// Enumeration: literals in declaration order.
    Enum(Vec<String>),
    /// Array type: element width + total depth (memories) + per-index
    /// dimensions [(low, size), …] for multi-dimensional flat indexing.
    /// `elem_name` is the element type mark (for arrays of records, so
    /// `arr(i).field` can be lowered). `asc` is the single concrete range's
    /// direction (`None` for unconstrained/multi-dimensional index
    /// constraints): an ascending array addresses element 0 at the value's
    /// most significant bits, a descending one at the least significant —
    /// element/slice remaps need it when the object declares no constraint
    /// of its own.
    Array {
        elem: usize,
        depth: usize,
        dims: Vec<(i64, usize)>,
        /// Per-index-dimension enumeration literal lists, aligned with the
        /// declaration's index-def order (empty vec = a numeric dim). An
        /// enum-indexed element read (`ok_i(float_to_integer_truncate)`)
        /// renders the literal, not the flat position — the watch element
        /// lines answer from this through the flat signal's copy.
        index_enums: Vec<Vec<String>>,
        /// Number of index dimensions: `dims.len()` when constrained, the
        /// declaration's comma-separated index-range count when
        /// unconstrained (an unconstrained type records no dims).
        ndims: usize,
        elem_name: Option<String>,
        asc: Option<bool>,
    },
    /// Record type: fields as (name, width, signed) in declaration order.
    /// Lowered as one flat vector; the first declared field is the MSB.
    /// `field_asc` carries the field's array direction when the field is
    /// constrained at the record declaration (ascending = `Some(true)`,
    /// descending = `Some(false)`, unconstrained/unknown = `None`) — element
    /// and slice reads of a field need it to map indices to bits.
    Record {
        fields: Vec<(String, usize, bool)>,
        field_asc: Vec<Option<bool>>,
    },
    /// Protected type (VHDL-2008): objects are 64-bit handles into the
    /// simulator's object store (same model as SV classes); state lives in
    /// the object word, methods are `t::m` functions.
    Handle,
}

/// Position of a character literal (`'S'`) in an enumeration's literal
/// list: the literals are stored lowercased.
pub(crate) fn enum_char_pos(lits: &[String], text: &str) -> Option<usize> {
    let c = text.trim_matches('\'').to_ascii_lowercase();
    lits.iter().position(|l| *l == c)
}

/// Enumerations whose char-literal elements must keep the metabit/ASCII
/// lowering: `character` (256 literals — ASCII IS its position),
/// std_ulogic/std_logic (the 9-value alphabet — the metabit path is the
/// proven std_logic machinery), and bit ('0'→0, '1'→1 is already its
/// position).
pub(crate) fn enum_char_pos_disabled(lits: &[String]) -> bool {
    lits.len() == 256 || lits == ["u", "x", "0", "1", "z", "w", "l", "h", "-"] || lits == ["0", "1"]
}

/// A protected type's layout: state variables as (name, width, lsb, signed)
/// in declaration order (first declared = MSB of the object word), plus the
/// method names declared in the protected header.
#[derive(Clone, Debug, Default)]
pub struct ProtType {
    pub fields: Vec<(String, usize, usize, bool)>,
    pub methods: Vec<String>,
    /// State-variable initializers (field name → lowered expr), written by
    /// the generated `t::new` constructor.
    pub inits: Vec<(String, Expr)>,
}
