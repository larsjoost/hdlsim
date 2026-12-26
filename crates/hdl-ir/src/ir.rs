//! Module-level IR (before elaboration).
//!
//! One module = ports + signals + continuous assigns + processes + functions +
//! instances. Ids are arena indices into the module's vectors. Expressions
//! reference signals by `SigId` within the same module; elaboration
//! ([`crate::elab`]) remaps them into the flat signal space.

use crate::value::{BinOp, UnOp, Value};
use hdl_syntax::source::Span;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub use formals::{dim_attr, parse_dim_attr, FormalClass};
pub use stmt_util::is_bodiless;
mod stmt_util;

/// Field-level serializer for `Stmt::Spanned::span`: `Span`/`FileId` live in
/// `hdl-syntax`, which is deliberately dependency-free — serialize the parts
/// as plain numbers instead of adding serde to that crate.
pub mod serde_span {
    use hdl_syntax::source::Span;
    use serde::{Serialize, Serializer};
    pub fn span<S: Serializer>(sp: &Span, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Parts {
            file: u32,
            start: u32,
            end: u32,
        }
        Parts {
            file: sp.file.0,
            start: sp.start,
            end: sp.end,
        }
        .serialize(s)
    }
}

pub type SigId = u32;
pub type ModId = u32;

#[derive(Clone, Debug, Default)]
pub struct Design {
    pub modules: Vec<ModuleIr>,
    /// Name of the top module to elaborate, if chosen.
    pub top: Option<String>,
    /// Lowered packages by unit name (`std_logic_1164`, ...), so other files
    /// can make them visible with `use lib.pkg.all;` (see
    /// [`crate::vhdl_lower`]).
    pub packages: HashMap<String, std::rc::Rc<crate::vhdl_lower::PackageIr>>,
    /// Lowered configuration declarations by unit name, so instantiations
    /// (`label : configuration work.cfg`) and `--top cfg` resolve (see
    /// [`crate::vhdl_lower::ConfigIr`]).
    pub configurations: HashMap<String, std::rc::Rc<crate::vhdl_lower::ConfigIr>>,
    /// Const-eval fallback shared by every file lowering in this design: all
    /// packages' function bodies grouped by lowercase name (the lowerer's
    /// `funcs_ce`). Kept in sync as packages enter `self.packages` (one
    /// clone per function per design), because rebuilding it per lowered
    /// file — which re-clones the whole package closure several times per
    /// file — is quadratic and dominated large library compiles.
    pub pkg_funcs: std::rc::Rc<HashMap<String, Vec<std::rc::Rc<FuncIr>>>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModuleIr {
    pub name: String,
    pub params: Vec<ParamIr>,
    pub ports: Vec<PortIr>,
    /// All signals of the module, including ports (ports reference their signal).
    pub signals: Vec<SignalIr>,
    pub assigns: Vec<AssignIr>,
    pub processes: Vec<ProcessIr>,
    pub functions: Vec<FuncIr>,
    pub instances: Vec<InstIr>,
    /// Timescale unit in femtoseconds (from `` `timescale ``), default 1 ns.
    pub time_unit_fs: u64,
    /// Timescale PRECISION in femtoseconds (`1ns/1ps` → 1000): `%t` prints
    /// time scaled to the precision. Defaults to the unit.
    #[serde(default = "default_time_precision_fs")]
    pub time_precision_fs: u64,
    /// Source language, which controls elaboration and assignment semantics.
    pub is_vhdl: bool,
    /// Signal name → inclusive bit ranges of real-typed record fields
    /// (`type c is record re, im : real; end record;` → the whole signal).
    /// The simulator decodes those slices as IEEE-754; everything else as an
    /// integer bit pattern (VHDL records flatten to one vector per signal).
    pub real_ranges: HashMap<String, Vec<(u32, u32)>>,
    /// Signal name → per-dimension (low, count) of ONE element of an
    /// array-of-array (mem) signal (`mv : array of matrix_t(0 TO 4, 0 TO 7)`
    /// → `[(0, 5), (0, 8)]`; the signal's own `dims` cover only the outer
    /// index). Elaboration reads it when bridging a port whose actual is a
    /// mem-word element: an unconstrained port's bridge otherwise carries no
    /// dims and the child's runtime dim-shape reads (`SigAttr` `dimK_*`)
    /// answer 0.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub elem_dims: HashMap<String, Vec<(i64, usize)>>,
    /// Signal name → per-dim enumeration literal lists of an enum-indexed
    /// array signal (`type grid_t is array (unit_k) of std_ulogic` —
    /// dim 0's list is `["u_alpha", …]`). The watch element lines render
    /// the index's literal instead of the flat integer position. Recorded
    /// from the array type's index defs (see `TypeInfo::Array
    /// index_enums`); empty vec = a numeric dim.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub index_enums: HashMap<String, Vec<Vec<String>>>,
    /// Process-local variables whose array constraint reads signals at
    /// runtime (registered at the element width): `(flat signal name,
    /// bit-width expr, init expr)`, in registration order. The simulator
    /// folds the width once at startup — a process variable's subtype is
    /// fixed at elaboration (LRM 1076 §12.3), so the signals' initial
    /// values are the contract — and re-evaluates the init over the folded
    /// width. Element addressing and shape binds read the recorded
    /// expressions through the same maps the subprogram-local fold uses
    /// (`sig_dynw` / `fn_local_dims`), so no separate runtime dim state
    /// exists for these slots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proc_dyn_locals: Vec<(String, Expr, Option<Expr>)>,
    /// Debug only (`--dump-maps`): signal id (module-relative) → array
    /// dims [(low, size), …] as believed at the end of lowering this unit.
    /// Not consumed by the kernel; omitted when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sig_dims_debug: Option<HashMap<u32, Vec<(i64, usize)>>>,
}

#[allow(dead_code)]
fn default_time_precision_fs() -> u64 {
    1_000_000
}

impl Default for ModuleIr {
    fn default() -> Self {
        ModuleIr {
            name: String::new(),
            params: Vec::new(),
            ports: Vec::new(),
            signals: Vec::new(),
            assigns: Vec::new(),
            processes: Vec::new(),
            functions: Vec::new(),
            instances: Vec::new(),
            time_unit_fs: 1_000_000,
            time_precision_fs: 1_000_000,
            is_vhdl: false,
            real_ranges: HashMap::new(),
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            sig_dims_debug: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ParamIr {
    pub name: String,
    pub default: Value,
    /// Type-mark name of the generic (records: the registered record name;
    /// scalars: the bare mark, e.g. `integer`) — restored into the
    /// architecture scope's `const_types` so a use of the generic recovers
    /// its signedness and record field selects resolve when the
    /// architecture is lowered in a fresh scope (separate file).
    pub ty: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortIr {
    pub name: String,
    pub dir: Dir,
    pub sig: SigId,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Dir {
    In,
    Out,
    Inout,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum SignalOrigin {
    /// User-declared signal, variable, or port.
    #[default]
    Normal,
    /// Materialized constant-array memory (`__const_<name>`).
    ConstMemory,
    /// Process-local variable (`__p{proc_idx}_var_{name}`).
    ProcessVar,
    /// Verilog class object memory (`__objmem_<name>`).
    ObjMem,
    /// Other compiler-generated hidden signal (`__for_`, `__up_`,
    /// `__foreach_`, `__udp_`, …).
    Hidden,
}

#[derive(Clone, Debug, Serialize)]
pub struct SignalIr {
    pub name: String,
    pub width: usize,
    pub kind: SigKind,
    pub init: Option<Value>,
    /// `Some(depth)` for memories: `reg [7:0] mem [0:255]` → width 8, mem 256.
    pub mem: Option<usize>,
    /// VHDL `signed` types (and Verilog `signed` regs): arithmetic/comparisons
    /// sign-extend instead of zero-extend.
    pub signed: bool,
    /// Origin classification: replaces name-prefix parsing for detecting
    /// compiler-generated signals. Defaults to `Normal` for backward
    /// compatibility with cached IR.
    #[serde(default)]
    pub origin: SignalOrigin,
    /// User resolution function of a resolved subtype (`subtype s is f t`):
    /// multi-driven signals of this subtype resolve through `f`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub res_fn: Option<String>,
    /// Static per-dimension (low index, element count) of a multi-dim
    /// array object (`m : matrix_t(0 TO 4, 0 TO 7)` → `[(0, 5), (0, 8)]`).
    /// Empty for 1-D and scalar objects. Elaboration copies it onto the
    /// flat signal, where runtime dim-shape reads (`SigAttr`
    /// `dimK_lo`/`dimK_count`) answer from it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dims: Vec<(i64, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum SigKind {
    Wire,
    Reg,
    Input,
    Output,
    Inout,
    /// Loop variable of a generate-for (elaboration-time constant).
    Genvar,
    /// Verilog `real` / VHDL `real`: 64-bit, value is the f64 bit pattern.
    Real,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssignIr {
    pub lhs: Expr,
    pub rhs: Expr,
    /// Source location of the concurrent assignment (`file:line:col`),
    /// rendered at lowering time — the AOT capability check reports it as
    /// where an unsupported expression sits. `None` for synthesized assigns
    /// (gate resolution, elaboration port wiring).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProcessIr {
    pub kind: ProcKind,
    pub sens: Sens,
    pub body: Stmt,
    /// VHDL source label (`lbl : process ...`) or empty for unlabeled
    /// processes and all Verilog processes. The elaborator's process names
    /// prefer it (`<scope>.<label>` over `<scope>.p<N>`), so probes can
    /// address the process as written in the source.
    pub label: String,
    /// Human-readable origin for debug/wave display, e.g. "always @(posedge clk)".
    pub origin: String,
    /// Instance-path suffix of the enclosing generate blocks (`lane_gen(0)`,
    /// dotted when nested; VHDL parentheses, Verilog brackets; empty outside
    /// generates). The elaborator appends it to the module's instance prefix
    /// to build `FlatProc::scope`, so the transcript can attribute a report
    /// to the exact unrolled instance.
    pub gen_scope: String,
    /// Run once at t=0 before waiting on `sens`. VHDL processes always do;
    /// Verilog `always @(...)` blocks do not.
    pub initial: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum ProcKind {
    Always,
    Initial,
}

#[derive(Clone, Debug, Serialize)]
pub enum Sens {
    /// Explicit sensitivity list with edge kinds.
    List(Vec<Edge>),
    /// `@*` — all signals read by the body, computed during lowering.
    All,
}

#[derive(Clone, Debug, Serialize)]
pub struct Edge {
    pub sig: SigId,
    pub kind: EdgeKind,
    /// Verilog `iff` event qualifier (SV LRM 9.4.2.3): the edge fires only
    /// when this condition is true at the edge. `None` = unconditional.
    pub iff: Option<Expr>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum EdgeKind {
    Pos,
    Neg,
    Any,
}

/// Formal argument mode (LRM 1076 §4.3): `in` (default), `inout`, `out`.
/// Only procedures carry non-`in` formals: on return, a caller's `variable`
/// actual of an `inout`/`out` formal receives the formal's final value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ArgMode {
    In,
    Inout,
    Out,
}

/// A shape-bound (unconstrained 1-D) formal's call-time index shape. The
/// formal's body is lowered once, but element/slice addressing depends on the
/// actual's range direction and low bound — each call binds them through two
/// hidden frame slots the body's addressing reads (LRM 1076 §5.2: an
/// unconstrained formal takes the actual's index range).
#[derive(Clone, Debug, Serialize)]
pub struct FormalShape {
    /// Position of the formal in [`FuncIr::args`].
    pub formal: usize,
    /// Hidden 32-bit slots: the actual's low bound, and 1 for an ascending
    /// (`to`) actual / 0 for descending (`downto`).
    pub lo: SigId,
    pub asc: SigId,
    /// Per-dimension hidden slots (lo, size), one entry per index
    /// dimension of the formal's array type (dim 0's lo reuses [`Self::lo`]).
    /// Multi-dimensional element addressing folds flat
    /// `((i0-lo0)*n1 + (i1-lo1))*…` through these; a 1-D formal has
    /// exactly one entry and adds no slots beyond lo/asc/n0.
    pub dims: Vec<(SigId, SigId)>,
    /// Binding used when a call node carries no [`ShapeBind`] for this
    /// formal (the call was lowered against an interface-only stub, or the
    /// actual's shape is not statically known): the kernel convention the
    /// formal would otherwise address with — (1, ascending) for `string`,
    /// else (0, descending), matching the pre-shape lowerings bit for bit.
    pub fb_lo: i64,
    pub fb_asc: bool,
}

/// One formal's shape binding on a call node: the actual's low bound and
/// direction as expressions evaluated in the caller's context. Keyed by
/// formal position, not carried in `args`, so overload candidates that need
/// no shape ignore it and every arity/width dispatch check stays untouched.
///
/// `ty` is the actual's declared (lowercased) type mark, empty when unknown.
/// A bind exists only for formals that are unconstrained in some candidate,
/// and the mark lets dispatch separate same-width overloads whose formals
/// differ only by type (`conv_integer(unsigned)` vs
/// `conv_integer(std_ulogic_vector)`, both w1): VHDL has no implicit
/// conversion between them, so only the type-matching candidate is legal.
#[derive(Clone, Debug, Serialize)]
pub struct ShapeBind {
    pub formal: usize,
    pub lo: Expr,
    pub asc: Expr,
    /// Per-dimension (low bound, size) of the actual, in the caller's
    /// context — the multi-dimensional fold's constants come from here
    /// (the actual's recorded dims), while `lo`/`asc` keep serving the
    /// 1-D element/slice addressing.
    pub dims: Vec<(Expr, Expr)>,
    pub ty: String,
}

/// Per-formal real-field bit ranges of a subprogram's arguments
/// (`FuncIr::arg_real_ranges`), parallel to the formal list.
pub type RealRanges = Vec<Vec<(u32, u32)>>;

/// Per-slot real-field ranges of a subprogram's locals
/// (`FuncIr::local_real_ranges`): (slot id, ranges).
pub type LocalRealRanges = Vec<(SigId, Vec<(u32, u32)>)>;

#[derive(Clone, Debug, Serialize)]
pub struct FuncIr {
    pub name: String,
    pub ret_width: usize,
    /// (name, width, declared type name lowercased) of arguments, in order.
    /// The type is empty when unknown (Verilog, synthesized stubs) — it
    /// disambiguates same-width overloads at dispatch: the three
    /// unconstrained vector formals of `conv_float_phase` (`signed`,
    /// `unsigned`, `std_ulogic_vector`, all w1) are told apart only by this,
    /// and picking wrong one makes the delegating bodies recurse forever.
    pub args: Vec<(String, usize, String)>,
    /// Indices (into `args`) of formals whose type mark is an enumeration.
    /// An enum formal's frame slot is plain bits of the slot width (the
    /// literal positions), so the AOT function subset can treat it like an
    /// integer-family scalar — but `formal_types` alone cannot tell an
    /// enum mark from an aggregate mark (a record), whose slot the body
    /// may splice field-wise. Empty when no formal is enum-typed.
    #[serde(default)]
    pub formal_enums: Vec<usize>,
    /// Per-formal mode, parallel to `args`. Functions are always `In`;
    /// Verilog tasks record no directions today and stay `In`.
    pub modes: Vec<ArgMode>,
    /// Per-formal object class, parallel to `args`. Empty when the lowerer
    /// records no class (Verilog, builtin stubs) — the runtime then keeps
    /// the pre-class copy-back behavior.
    #[serde(default)]
    pub classes: Vec<FormalClass>,
    /// Shape-bound (unconstrained 1-D) formals: the hidden shape slots their
    /// bodies address through, in slot order. Empty when every formal is
    /// scalar or statically constrained (all Verilog subprograms, e.g.).
    pub hidden: Vec<FormalShape>,
    /// Per-formal real-field bit ranges for record formals whose fields
    /// include IEEE-754 reals (parallel to `args`, empty elsewhere). Frame
    /// slots carry no type registry at runtime, so the simulator decodes
    /// those slices of a formal slot as reals (see the sim's `sel_real`).
    pub arg_real_ranges: Vec<Vec<(u32, u32)>>,
    /// The same for record-typed local variables: (slot id, real-field
    /// ranges). A field write splices raw bits into the slot, so a later
    /// read needs this to decode the f64 pattern as a number — without it
    /// `real'image(v.field)` prints the raw pattern as an integer.
    pub local_real_ranges: Vec<(SigId, Vec<(u32, u32)>)>,
    /// The return type mark, lowercased (`real_arr_3`, `real`), empty when
    /// unknown (Verilog, synthesized stubs). Array element reads over a
    /// zero-formal call result (`F(i)` where F takes no arguments) need the
    /// return type's element width; a scalar/record return keeps such a
    /// suffix a (dropped-argument) call.
    pub ret_ty: String,
    /// Const-evaluated default value per formal (same order as `args`),
    /// `None` where the formal has no default. A call may omit trailing
    /// actuals whose formals carry `Some`. Empty when no formal has one.
    pub defaults: Vec<Option<Value>>,
    pub locals: Vec<SignalIr>,
    /// Locals whose declared constraint depends on subprogram formals
    /// (`variable s : string(1 to size)`): registration folds them to the
    /// fallback width because formals have no values yet, so const-eval
    /// re-folds the recorded bit-width expression per call and grows the
    /// slot. Empty for locals with static constraints.
    pub dyn_locals: Vec<(SigId, Expr)>,
    /// Uplevel references in the body: (shadow slot id, enclosing flat id).
    /// A body reference to an enclosing scope's object whose flat id falls
    /// inside this subprogram's slot range would collide with an own slot
    /// (slot ids alias the flat id space), so the lowerer allocates a
    /// shadow local slot for it; the kernel seeds that cell from the flat
    /// object at call time and forwards writes back. Ids at or above the
    /// slot count need no shadow (the frame never covers them).
    #[serde(default)]
    pub uplevel: Vec<(SigId, SigId)>,
    pub body: Stmt,
}

#[derive(Clone, Debug, Serialize)]
pub struct InstIr {
    pub module: String,
    pub name: String,
    /// Generic/parameter overrides: `Some(name)` for a named association,
    /// `None` for a positional one (bound to the target's parameters in
    /// declaration order during elaboration — the target's list is not
    /// visible while lowering).
    pub param_overrides: Vec<(Option<String>, Expr)>,
    pub conns: Vec<Conn>,
    /// Configuration bound to this instance (`configuration work.cfg` or a
    /// `for label : comp use configuration ...;` specification); elaboration
    /// applies its block bindings to this instance's subtree.
    pub config: Option<String>,
    /// Source location of the instantiation statement (`file:line:col`),
    /// rendered at lowering time — the "unknown design unit" elaboration
    /// error reports it as where the unit is required. `None` for
    /// synthesized instances (BMC wrappers, docs fixtures).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub enum Conn {
    Named(String, Expr),
    Positional(Expr),
    /// `.name` shorthand: bind this port to the same-named signal in the
    /// enclosing scope (resolved during elaboration).
    ByName(String),
    /// `.*`: bind every port not otherwise connected to the same-named signal
    /// in the enclosing scope (SV LRM 23.3.2.4; resolved during elaboration,
    /// error on a port with no matching signal).
    Wildcard,
}

mod formals;
pub(in crate::ir) mod ir_stmt;
mod sigs;
mod sigs_driven;
pub use ir_stmt::{Expr, Stmt};
