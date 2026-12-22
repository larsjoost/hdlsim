//! The `Lower` context type: the state threaded through every VHDL lowering
//! submodule. Its fields are the module's real interface — each submodule's
//! `//!` header states which fields it owns. The blank constructor
//! (`Lower::new`) and the type's core methods stay at the vhdl_lower module
//! root.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move; the move forces
//! `pub(super)` on the type and its fields — they were module-private only
//! because they lived at the module root).

use super::*;

/// The VHDL lowering context: one per design file, carrying the source
/// database, the diagnostics sink, and every scope table the lowering
/// submodules share.
pub(super) struct Lower<'a> {
    pub(super) db: &'a SourceDb,
    pub(super) diags: &'a mut Vec<Diagnostic>,
    /// Compile-time constants in scope (enum literals, constants, generics).
    pub(super) consts: Rc<HashMap<String, Value>>,
    /// Constant name -> type mark, so record/array-typed constants can be
    /// materialized as hidden signals for runtime indexing (`c(i).field`).
    pub(super) const_types: HashMap<String, String>,
    /// Constant name → record field layout with subtype-constraint widths
    /// (`const c : t_rec(f(31 downto 0)) := …` overrides the unconstrained
    /// type's field widths so `c.f` slices the right bits).
    pub(super) const_rec_layout: HashMap<String, Vec<(String, usize, usize)>>,
    /// User function bodies in scope (package functions via `use`), for
    /// const-evaluating calls in constant initializers.
    /// Lowered functions/procedures by bare name. Overloads (same name,
    /// different signatures) coexist as candidates; `register_func` keeps
    /// the map invariant and const-eval picks by argument fit.
    pub(super) funcs: HashMap<String, Vec<FuncIr>>,
    /// Packages already bulk-merged (`use lib.pkg.all`) into this scope —
    /// merging is transitive, so without this the same package closure is
    /// re-cloned (types/consts/functions) once per use clause per file.
    pub(super) merged_all: std::collections::HashSet<String>,
    /// Const-eval fallback: function bodies from every known package,
    /// shared design-wide (`Design::pkg_funcs`) and only consulted when the
    /// direct `self.funcs` map misses. A use clause may merge only one
    /// function of a package, yet its body may legally call a
    /// package-internal sibling (visible at the body's declaration site), so
    /// nested const-eval resolves against this wider table when the direct
    /// map misses. Cross-file packages only: same-file packages register
    /// their functions into `self.funcs` directly.
    pub(super) funcs_ce: std::rc::Rc<HashMap<String, Vec<std::rc::Rc<FuncIr>>>>,
    /// Type marks in scope (built-ins + user type/subtype decls).
    pub(super) types: HashMap<String, TypeInfo>,
    /// Subtype name -> constrained width, so `signal x : my_subtype` (no
    /// constraint at the use site) keeps the subtype's width.
    pub(super) type_widths: HashMap<String, usize>,
    /// Element width per Vector-subtype name (`string` subtypes: 8) —
    /// `array_elem_width` consults it; exported via
    /// [`PackageIr::type_elem`] for cross-file folds.
    pub(super) type_elem: HashMap<String, usize>,
    /// Subtype name -> constrained range [(low, size), …] for vector
    /// subtypes, so aggregates and `'range`/`'length` see the subtype's
    /// bounds (Array subtypes carry theirs in `TypeInfo::Array.dims`).
    pub(super) type_dims: HashMap<String, Vec<(i64, usize)>>,
    /// Direction per vector-subtype name (`subtype t is unsigned(0 to 3)`
    /// → true). `unsigned`/`signed` are Vector type marks, so the subtype's
    /// direction has no `TypeInfo::Array.asc` to ride on — without it a
    /// signal (or record field) of the subtype addresses elements as if
    /// descending and reads element 0 from the wrong end. Exported via
    /// [`PackageIr::type_asc`] for cross-file folds.
    pub(super) type_asc: HashMap<String, bool>,
    /// Subtype name -> user resolution function (`subtype s is f t`):
    /// signals declared with the subtype resolve multi-driver values
    /// through `f` (LRM 1076 resolution).
    pub(super) subtype_resfn: HashMap<String, String>,
    /// Array type name → (element low bound, element direction, element's
    /// own element width) for arrays whose element is a constrained vector
    /// (`array (natural range <>) of std_ulogic_vector(0 to W-1)`). A slice
    /// over one of its memory elements (`arr(i)(a to b)`) indexes the
    /// ELEMENT's value, whose layout follows the element's direction — an
    /// ascending element mirrors (element k = value bit W-1-k) and the raw
    /// bounds land the window at the wrong end. Element width 1 unless the
    /// element is itself a multi-bit-element array (array of `string`).
    pub(super) type_elem_asc: HashMap<String, (i64, bool, usize)>,
    /// Array type name → the element constraint's full dims for arrays
    /// whose element is a constrained multi-dim array (`array (natural
    /// range <>) of matrix_t(0 TO 4, 0 TO 7)`). A fully-indexed element
    /// select of such a signal (`arr(5)`, a whole matrix row) presents
    /// the ROW's own index space to a callee — its registered dims only
    /// cover the outer index, so the row's `(lo, n)` dims come from here.
    pub(super) type_elem_dims: HashMap<String, Vec<(i64, usize)>>,
    /// Signal id → the same element shape as [`Self::type_elem_asc`],
    /// copied onto each object of the array type at declaration (the
    /// object's type mark keys the type map). Builtin-vector elements keep
    /// `sig_elem_arr`/`sig_arr_type` empty (`as_elem_array` only matches
    /// array-of-array types), so the slice route keys on this instead.
    pub(super) sig_elem_asc: HashMap<SigId, (i64, bool, usize)>,
    /// Signal/variable name → signal id in the current module.
    pub(super) names: HashMap<String, SigId>,
    /// Signal id → memory depth (for `name'range` loops over arrays).
    pub(super) mems: HashMap<SigId, usize>,
    /// Signal id → signed flag (for `resize`/`to_signed` context).
    pub(super) sig_signed: HashMap<SigId, bool>,
    /// Type marks whose left value is `false` (LRM 1076 §5.2.3: boolean and
    /// its subtypes). A signal of such a type without an initializer starts
    /// FALSE, not X — `q.valid = (rdy = '1')` style asserts compare it on
    /// the first clock, before any driver, and must see the LRM default.
    pub(super) bool_types: std::collections::HashSet<String>,
    /// Signal id → std_logic_arith comparison class (see [`ObjClass`]).
    pub(super) sig_class: HashMap<SigId, ObjClass>,
    /// std_logic_arith's wrap-semantics mixed comparisons are in scope
    /// (this file's use clauses, or the inherited entity context).
    pub(super) arith_visible: bool,
    /// Signal id → record type name (for `sig.field` selects), if record-typed.
    pub(super) sig_rec: HashMap<SigId, String>,
    /// Signal id → constrained record field layout (name, offset, width)
    /// from the decl's subtype constraint (`port (p : t_rec(f(31 downto 0))`),
    /// so `p.f` slices the right bits when the type's fields are unconstrained.
    pub(super) sig_rec_layout: HashMap<SigId, Vec<(String, usize, usize)>>,
    /// Signal id → the object's declared (lowercased) type mark. Feeds the
    /// call-site shape binds' `ty` so dispatch can separate same-width
    /// overloads that differ only by formal type.
    pub(super) sig_type: HashMap<SigId, String>,
    /// (record type, field name) → effective element dims [(low, size), …]
    /// for fields whose type is an unconstrained array with a decl-site
    /// constraint (`leaves : leaf_vec_t(0 to 3)`) — the chain walker needs
    /// the low bound to flatten indexes over the field's slice.
    pub(super) rec_field_dims: HashMap<(String, String), Vec<(i64, usize)>>,
    /// Package-level signal / shared variable name → type mark, so that
    /// `name.field` (record field) and `name.method(...)` (protected type)
    /// resolve when lowering package bodies.
    pub(super) pkg_sig_types: HashMap<String, String>,
    /// Package-level signal widths (name → width) from merged packages.
    pub(super) pkg_sig_widths: HashMap<String, usize>,
    /// Signal id → element record type name for arrays of records, so
    /// `arr(i).field` lowers to a slice of the memory element.
    pub(super) sig_elem_rec: HashMap<SigId, String>,
    pub(super) sig_elem_arr: HashMap<SigId, String>,
    /// Signal id → the object's own array type mark for arrays of records,
    /// so an operator on the whole array (`a * b`) dispatches by the
    /// array's type, not its element's (`sig_elem_rec` stays the element
    /// view for field selects).
    pub(super) sig_arr_type: HashMap<SigId, String>,
    /// Signal id → width in bits (for `'length`/`'high`/… attributes).
    pub(super) sig_width: HashMap<SigId, usize>,
    /// Signal id → array dimensions [(low, size), …] (for `m(i, j)` flat index).
    pub(super) sig_dims: HashMap<SigId, Vec<(i64, usize)>>,
    /// Signal id → per-dim (low, size) of ONE element of an array-of-array
    /// (mem) signal — the element's own index shape from
    /// `type_elem_dims`. Elaboration bridges a port whose actual is a
    /// mem-word element with these dims (an unconstrained port records
    /// none); see `ModuleIr::elem_dims`.
    pub(super) sig_elem_dims: HashMap<SigId, Vec<(i64, usize)>>,
    /// Per-dim enumeration literal lists of enum-indexed array signals
    /// (`type grid_t is array (unit_k) of std_ulogic`): the watch element
    /// lines render the literal, not the flat position. Snapshotted with
    /// the entity's maps like `sig_elem_dims`.
    pub(super) sig_index_enums: HashMap<SigId, Vec<Vec<String>>>,
    /// Constant/generic name → array dimensions [(low, size), …] from its
    /// decl constraint, default, or aggregate actual — lets `'length(d)` /
    /// `'high(d)` fold on multidimensional constants and generics (the
    /// object constraint is not part of the type mark, so `types` alone
    /// only knows the unconstrained base's dims).
    pub(super) obj_dims: ObjDims,
    /// Constant/generic name → per-dim ascending flags (`obj_asc`), from the
    /// decl constraint or value shape — index/slice addressing remaps.
    pub(super) obj_asc: HashMap<String, Vec<bool>>,
    /// Signal id → (low bound, ascending?) of a vector's own index
    /// constraint — ascending ranges (`0 to N-1`) address flat bits
    /// mirrored (element k = value bit W-1-k), so slices must remap.
    pub(super) sig_asc: HashMap<SigId, (i64, bool)>,
    /// Signal id → element width in bits for multi-bit-element vectors
    /// (`string`: 8-bit characters) — index/slice bounds are element
    /// positions, not bit positions, so addressing must scale by this.
    /// Absent = 1-bit elements (plain vectors).
    pub(super) sig_elem: HashMap<SigId, usize>,
    /// Signal id → bit-width expression for function locals whose
    /// constraint hangs on a subprogram formal (`string(1 to size)`) —
    /// index/slice remaps must use the per-call width, not the recorded
    /// fallback (`FuncIr.dyn_locals` is the const-eval twin).
    pub(super) sig_dynw: HashMap<SigId, Expr>,
    /// Total bits of the assignment/initializer target while its aggregate
    /// expression lowers, when the target is a string (8-bit elements): an
    /// `(others => ' ')` replicate must cover the whole target, and without
    /// the target context it baked a fixed 32-bit count. `None` outside
    /// string-target aggregate lowering keeps every other aggregate at its
    /// previous behavior.
    pub(super) agg_target_w: Option<usize>,
    /// Access type name → designated type name, so `p.field` on an
    /// access-to-record lowers as an implicit `.all` dereference.
    pub(super) access_inner: HashMap<String, String>,
    /// (record type, field) → field type mark, for nested record selects
    /// (`rv.param.distribution`).
    pub(super) rec_field_ty: HashMap<(String, String), String>,
    /// User-declared physical type unit name -> value in the type's base
    /// unit (`units angstrom; nm = 10 angstrom; ...` -- `nm` -> 10). Lets
    /// physical literals (`1.5 cm`) and bare unit names (`mm`) lower to a
    /// base-unit integer instead of erroring.
    pub(super) phys_units: HashMap<String, u64>,
    /// Hidden signals allocated while lowering statements (for-loop vars),
    /// appended to the module after the process body is lowered.
    pub(super) extra_signals: Vec<SignalIr>,
    /// `module.signals.len()` captured when statement lowering starts.
    pub(super) extra_base: usize,
    /// Enclosing function scopes while lowering a nested function body, so a
    /// reference to an outer parameter/local (`buf.all` inside a nested
    /// function) resolves instead of erroring.
    pub(super) names_stack: Vec<HashMap<String, SigId>>,
    /// Enclosing loop labels while lowering a statement sequence
    /// (`L1 : LOOP …`), innermost last — `EXIT L1` counts the loops to
    /// unwind from this stack. `None` for unlabeled loops.
    pub(super) loop_labels: Vec<Option<String>>,
    /// Counter for auto-naming instances (the parser drops statement labels,
    /// so `InstIr.name` is always empty; elab needs unique prefixes).
    pub(super) inst_count: usize,
    /// Ports declared without a constraint (`port (a : in std_ulogic_vector)`)
    /// — their width is only known after port connection, so static
    /// attributes on them lower to runtime `Expr::SigAttr`.
    pub(super) uncon_ports: std::collections::HashSet<SigId>,
    /// Slot ids of the subprogram formals being lowered — their sizes come
    /// from the call's actuals, so `'length`/`'high` must fold symbolically
    /// even when a previously lowered subprogram left a stale `sig_width`/
    /// `sig_dims` entry for the same slot id (slot ids alias across
    /// subprograms).
    pub(super) fn_formals: std::collections::HashSet<SigId>,
    /// Slot extent (highest owned slot id + 1) of every OPEN subprogram
    /// scope, outermost first, current last. Slot ids alias across
    /// subprograms, so a nested subprogram's stale-entry drop must skip
    /// ids an enclosing scope still owns — its formals and locals are
    /// live and referenced from the nested body (`outer_formal.field`).
    /// Grows when a scope allocates locals; popped by the slot guard.
    pub(super) fn_open_slot_lens: Vec<usize>,
    /// Shape-bound (unconstrained 1-D vector) formal slot id → its hidden
    /// (lo, asc) shape slot ids. The body's element/slice addressing remaps
    /// through them (the formal takes the actual's index range, LRM 1076
    /// §5.2.1); taken and restored with the slot scope — ids alias across
    /// subprograms.
    pub(super) formal_dyn: HashMap<SigId, (SigId, SigId)>,
    /// Shape-bound (unconstrained array) formal slot id → its hidden
    /// per-dimension (lo, size) slot ids, one entry per index dimension.
    /// The body's multi-dimensional element addressing folds flat through
    /// them (see `flat_index_call`); taken and restored with the slot
    /// scope — ids alias across subprograms.
    pub(super) formal_dims: HashMap<SigId, Vec<(SigId, SigId)>>,
    /// Formal name → declared type-mark name (lowercase). Lets the
    /// element-dimension attribute fold (`g(k)'length(2)`) walk the
    /// formal's static type chain when the shape-bound formal has no
    /// recorded array type.
    pub(super) formal_ty_name: HashMap<String, String>,
    /// Function-local slot id → per-dimension (lo, size) width expressions
    /// for a local whose array constraint is runtime-valued (`variable m :
    /// matrix_t(0 to cx-1, 0 to cy-1)`). The body's multi-dimensional
    /// element addressing folds flat through them (see `slot_type_fold`);
    /// taken and restored with the slot scope — ids alias across
    /// subprograms.
    pub(super) fn_local_dims: HashMap<SigId, Vec<(Expr, Expr)>>,
    /// Process-local variables with runtime-valued array constraints,
    /// recorded at registration in order: `(flat signal name, bit-width
    /// expr, init expr)`. Snapshot into `ModuleIr::proc_dyn_locals` at the
    /// end of the unit; the simulator folds the width once at startup.
    pub(super) proc_dyn_locals: Vec<(String, Expr, Option<Expr>)>,
    /// `alias name is <expr>;` — name → lowered expression (slice/index
    /// aliases can't be a plain SigId). Whole-signal aliases are additionally
    /// inserted into `names`.
    pub(super) aliases: HashMap<String, Expr>,
    /// Record type of a record alias (`alias LAW : R'subtype is s.field;`), so
    /// `LAW.field` selects slice the aliased expression.
    pub(super) alias_rec: HashMap<String, String>,
    /// >0 while lowering binding-actual expressions in configuration
    /// > specifications: actuals name signals of the enclosing architecture,
    /// > which are not in scope design-wide, so E0401s are suppressed.
    pub(super) suppress_err: u32,
    /// Depth of function-body lowering. Inside a body, `names` holds exactly
    /// the formals/locals (slot map), so a formal must shadow an outer
    /// constant that reached the lowering env snapshot (an architecture
    /// constant `C_DATA` colliding with a formal `C_DATA` resolves to the
    /// formal — LRM 10.3 inner visibility).
    pub(super) fn_scope: usize,
    /// All packages visible while lowering this file (library packages from
    /// other files plus same-file ones), keyed by lowercased unit name —
    /// backs `use lib.pkg...;` inside declarative parts and package
    /// instantiations.
    pub(super) pkgs: HashMap<String, Rc<PackageIr>>,
    /// Configurations visible while lowering this file (design-wide, from
    /// other files plus same-file ones) — backs `configuration work.cfg`
    /// instantiations and `use configuration` binding indications.
    pub(super) cfgs: HashMap<String, Rc<ConfigIr>>,
    /// The design file currently being lowered (for re-applying its context
    /// clauses when re-lowering a generic package at an instantiation site).
    pub(super) file_root: Option<SyntaxNode>,
    /// Packages instantiated inside declarative parts (architecture/process/
    /// generate/package bodies) — returned with the file so they register on
    /// the design (their functions are needed at runtime).
    pub(super) inst_packages: Vec<PackageIr>,
    /// Per-entity snapshot of the signal-id → metadata maps. `SigId` is
    /// module-relative, so with several entities per file the maps would
    /// otherwise leak across entities; the architecture of entity E installs
    /// E's snapshot (see lower_architecture).
    pub(super) entity_maps: HashMap<String, SigMaps>,
    /// Same snapshots keyed by (source directory, lowercase entity name).
    /// Two libraries (or two directories of a whole-tree library) may declare
    /// same-named entities with different ports; the name-keyed map alone is
    /// first-wins and would install the wrong entity's scope into a pending
    /// architecture. The dir-keyed entry disambiguates siblings.
    pub(super) entity_maps_by_dir: HashMap<(String, String), SigMaps>,
    /// Delta of `consts`/`types` declared in the entity declarative part,
    /// exported to the entity's architectures via `SigMaps`.
    pub(super) entity_consts: HashMap<String, Value>,
    pub(super) entity_types: HashMap<String, TypeInfo>,
    /// Delta of `obj_dims` recorded in the entity declarative part (generics
    /// and entity constants), exported to the entity's architectures via
    /// `SigMaps` — per-file `obj_dims` maps don't cross files, so a generic's
    /// `'length(d)` in the architecture needs this handoff.
    pub(super) entity_obj_dims: ObjDims,
    /// Delta of `obj_asc` in the entity declarative part, via `SigMaps`
    /// (see `entity_obj_dims`).
    pub(super) entity_obj_asc: HashMap<String, Vec<bool>>,
    /// Delta of `aliases`/`alias_rec` declared in the entity declarative part,
    /// exported to the entity's architectures via `SigMaps` (entity-level
    /// `alias`/`signal` declarations are visible in every architecture of the
    /// entity, LRM 1076 §1.2 — the entity's declarative region encompasses
    /// its architectures).
    pub(super) entity_aliases: HashMap<String, Expr>,
    pub(super) entity_alias_rec: HashMap<String, String>,
    /// Set when re-lowering one entity as an elaboration variant (generic-map
    /// overrides); modules get the `<entity><suffix>` name.
    pub(super) variant: Option<VariantSpec>,
    /// Protected types (VHDL-2008): type name → state fields + methods.
    pub(super) prot_types: HashMap<String, ProtType>,
    /// Protected type whose body is currently being lowered (bare state-var
    /// and method references resolve against it).
    pub(super) prot_body_ctx: Option<String>,
    /// Signal id → protected type name (objects holding a 64-bit handle).
    pub(super) sig_prot: HashMap<SigId, String>,
    /// FuncIrs lowered inside protected bodies / ctor — drained into the
    /// enclosing package's or module's function list.
    pub(super) pending_funcs: Vec<FuncIr>,
    /// Suspension call graph over the registered designators (lowercase
    /// designator → direct suspension, edges, transitive can-reach).
    /// Built lazily on the first `refs_misexecuted_calls` query, then
    /// maintained incrementally by `invalidate_suspends_for` — a registry
    /// mutation rescans only the mutated designator's own bodies, and the
    /// monotone reachability flip propagates over reverse edges.
    pub(super) suspends: crate::vhdl_lower::call_refs::SuspGraph,
    /// Entity currently being lowered (variant override matching).
    pub(super) cur_entity: String,
    /// Scope label for `--dump-consts` records: the package name, or the
    /// `entity` / `entity/arch` module currently being lowered.
    pub(super) cur_scope: String,
    /// String-typed object context: string literals in the initializer of a
    /// `string` (or string-subtype) object are ASCII text, not bit strings —
    /// an all-alphabet literal like `"0x0000"` must lower 8 bits/char, or its
    /// `x` characters X-poison the value and kill `'length` downstream. Set
    /// around initializer lowering only (see `string_typed`).
    pub(super) str_ctx: bool,
    /// Report/assert message context: the message is type string (LRM
    /// 10.2/10.5), so a string literal in it is ASCII text even when every
    /// character is a std_logic alphabet letter. Narrower than `str_ctx` —
    /// character literals and nested call arguments (`boolean'image(unk =
    /// '1')`) keep their scalar semantics. Set around message lowering only.
    pub(super) report_ctx: bool,
    /// Expected type of the expression being lowered (from the assignment
    /// target), used to disambiguate overloads that differ only in return
    /// type (LRM 2.3/10.5). Set around RHS lowering, consulted by plain_call.
    pub(super) expected_ret_ty: Option<String>,
    /// Assignment-target context: the expression being lowered is an
    /// lvalue, so its call-shaped nodes are indexed chains (record fields,
    /// element selects — `memory_v(row)(col).parity(i)`), never function
    /// calls; the unknown-callee analysis error must not fire inside one
    /// (the chain machinery resolves the shape). Set around target lowering
    /// only — the target's INDEX expressions still lower as rvalues.
    pub(super) lhs_ctx: bool,
    /// Alias names exported by use'd packages (`PackageIr::alias_names`):
    /// an alias declaration is a visible declaration, so a call to one of
    /// these names is not an unknown-identifier error even though the
    /// per-file `aliases` table does not cross files. Consulted only by
    /// the unknown-callee guard in `plain_call`.
    pub(super) pkg_aliases: std::collections::HashSet<String>,
    /// Enclosing function's return type is string-typed: `RETURN "0"` in a
    /// string-returning function is text, so the return expression lowers in
    /// the string context (set in `lower_fn_into_slots`, consulted by
    /// `lower_return_stmt`).
    pub(super) fn_ret_str: bool,
    /// Names currently bound to no value whose X roots in an unbound formal
    /// generic (a required formal with no default, and constants derived from
    /// one): expressions referencing them are constant per instance, so their
    /// bare-context fold failure warns misleadingly and is skipped instead.
    pub(super) per_instance_names: std::collections::HashSet<String>,
    /// Impure function designators in this file (lowercase): `refs_impure_call`.
    pub(super) impure_fns: std::collections::HashSet<String>,
    /// Runtime-slot constant initializers awaiting the module's t=0 init
    /// process: `(slot id, init expr)` in declaration order (see
    /// `Lower::const_bind_runtime`).
    pub(super) pending_runtime_const_inits: Vec<(SigId, Expr)>,
    /// Sig ids of the runtime-slot constants already registered in this
    /// file (`runtime_const_slots`) — constants whose initializer reads
    /// one of these defer to the same t=0 init process, which assigns the
    /// slots in declaration order.
    pub(super) runtime_const_slots: std::collections::HashSet<SigId>,
    /// User-defined attribute names in scope (`attribute a : T;` in this file
    /// or a `use`d package) — `x'a` lowers to X silently for these.
    pub(super) attr_decls: std::collections::HashSet<String>,
    /// Counter for path-less file declarations: each gets a unique
    /// `$file:name#n` marker constant, resolved at runtime by file_open.
    pub(super) file_seq: u64,
    /// Generate blocks currently being unrolled, innermost last: one element
    /// per enclosing for-generate, `label(index)` (loop variable fallback
    /// when unlabeled). Processes and instances lowered inside get it as an
    /// instance-path suffix, so two unrolled lanes are distinguishable in the
    /// transcript and in signal names.
    pub(super) gen_path: Vec<String>,
}

impl Lower<'_> {
    /// Module-signal name for a declaration in the current lexical scope:
    /// inside a generate the gen_path prefix keeps per-iteration module
    /// signals distinct — the elaborator joins flat signal names from this,
    /// and a bare name would make every iteration's block-local signal one
    /// shared signal. The `names` bindings stay per-scope with the bare
    /// source name, so body references still resolve naturally.
    pub(super) fn module_sig_name(&self, n: &str) -> String {
        if self.gen_path.is_empty() {
            n.to_string()
        } else {
            format!("{}.{}", self.gen_path.join("."), n)
        }
    }

    /// Hidden signal name for a record/array constant: gen_path-aware so
    /// each generate iteration materializes its own slot — a shared
    /// `__const_<n>` would freeze iteration 0's value for the rest. The
    /// reference-side lookups construct this through the same helper.
    pub(super) fn hidden_const_name(&self, n: &str) -> String {
        if self.gen_path.is_empty() {
            format!("{}{}", crate::internal_names::CONST_MEM_PREFIX, n)
        } else {
            format!(
                "{}{}_{}",
                crate::internal_names::CONST_MEM_PREFIX,
                self.gen_path.join("."),
                n
            )
        }
    }
}
