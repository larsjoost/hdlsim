//! Elaboration: flatten the instance hierarchy into one flat signal space that
//! the simulation kernel executes directly.
//!
//! Strategy: recursive instantiation. Each module instance gets a scope; its
//! signals become flat signals with hierarchical names (`tb.dut.q`) used by the
//! wave display. Port connections that are plain signals become *aliases* (no
//! extra signal); anything else becomes an implicit wire plus a continuous
//! assign in the appropriate direction.
//!
//! Invariants:
//! - After elaboration every `Expr::Sig`/`Stmt` signal id indexes `Flat::signals`.
//! - `Flat::scopes` forms a tree rooted at `top_scope`.
//! - Elaboration errors are `Err(String)` with the instance path — no panics.

use crate::ir::*;
use crate::value::{Value, V0, V1, VDASH, VH, VL, VU, VW, VX, VZ};
use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;
mod error;
mod funcs;
mod generics;
mod inst;
mod inst_bind;
pub(in crate::elab) mod inst_conn;
mod params;
mod remap;
mod resolve_targets;

pub use error::ElabError;
use funcs::{dedup_functions, register_pkg_func_bodies};
use params::{bind_param_variants, resolve_positional_params};
pub use remap::{remap_expr, remap_stmt, resolve_hier_in_flat};
pub use resolve_targets::{unresolved_instance_targets, MissingUnit};

/// Field-level serializer for `FlatFunc::body` (`Arc<Stmt>`): serde needs the `rc` feature for `Arc<T>`, which this crate does not enable — serialize through the inner `Stmt` instead.
pub mod serde_arc {
    use super::Stmt;
    use serde::{Serialize, Serializer};
    use std::sync::Arc;
    pub fn stmt<S: Serializer>(b: &Arc<Stmt>, s: S) -> Result<S::Ok, S::Error> {
        Stmt::serialize(&**b, s)
    }
}

pub type FlatSigId = u32;
pub type ScopeId = u32;

#[derive(Clone, Debug, Serialize)]
pub struct Scope {
    pub name: String,
    pub parent: Option<ScopeId>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FlatSig {
    /// Full hierarchical name, e.g. `tb.dut.q`.
    pub name: String,
    pub width: usize,
    pub kind: SigKind,
    pub init: Option<Value>,
    /// `Some(depth)` for memories.
    pub mem: Option<usize>,
    pub scope: ScopeId,
    /// Signed arithmetic/comparison (VHDL `signed`, Verilog `signed`).
    pub signed: bool,
    /// Origin classification, copied from `SignalIr::origin` during
    /// elaboration. Replaces name-prefix parsing for detecting
    /// compiler-generated signals.
    #[serde(default)]
    pub origin: crate::ir::SignalOrigin,
    /// User resolution function of a resolved subtype (VHDL): multi-driven
    /// signals resolve through this function instead of last-write-wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub res_fn: Option<String>,
    /// Inclusive bit ranges of real-typed record fields: the simulator
    /// decodes those slices as IEEE-754 (see `ModuleIr::real_ranges`).
    pub real_ranges: Vec<(u32, u32)>,
    /// Static per-dimension (low index, element count) of a multi-dim
    /// array object, copied from the lowering's `sig_dims` (see
    /// `SignalIr::dims`). Empty for 1-D and scalar objects; the
    /// runtime `SigAttr` `dimK_lo`/`dimK_count` reads answer from here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dims: Vec<(i64, usize)>,
    /// Source language of the object's declarations: VHDL assignment
    /// targets of mismatched length keep their leftmost elements (LRM
    /// 1076 left-to-right element correspondence, Questa's lenient
    /// extension); Verilog keeps the low bits. Default false for
    /// backwards-compatible deserialization.
    #[serde(default)]
    pub is_vhdl: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FlatProc {
    pub kind: ProcKind,
    pub sens: Sens,
    pub body: Stmt,
    /// VHDL source label, empty for unlabeled processes and Verilog
    /// (`ProcessIr::label`; probe names prefer it).
    pub label: String,
    pub origin: String,
    /// Instance path of the enclosing scope (dotted instance labels,
    /// top-relative, exactly the signal-name prefix; empty at the top).
    pub scope: String,
    /// Run once at t=0 before waiting on `sens` (VHDL processes).
    pub initial: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FlatAssign {
    pub lhs: Expr,
    pub rhs: Expr,
    /// Source location of the concurrent assignment (`file:line:col`),
    /// rendered at lowering time — the AOT capability check reports it as
    /// where an unsupported expression sits. `None` for synthesized assigns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// A function body with its local slot space (`args` then `locals`).
#[derive(Clone, Debug, Serialize)]
pub struct FlatFunc {
    pub name: String,
    pub ret_width: usize,
    /// Return type mark (lowercased), carried from `FuncIr::ret_ty`. Array
    /// element reads over a zero-formal call result (`F(i)`) key on it.
    pub ret_ty: String,
    /// Number of formal arguments — resolves overloads (same name,
    /// different parameter count) when the simulator looks a call up.
    pub arity: usize,
    /// Width of each slot; slot ids in the body index this vector.
    pub slots: Vec<usize>,
    /// Lowercase declared type name per formal (`""` = unknown). Same-width unconstrained overloads (`signed` vs `unsigned` vs `std_ulogic_vector`, all w1) are distinguished by this at dispatch — widths alone cannot separate them, and a wrong pick lets the delegating overload bodies recurse to the depth guard.
    pub formal_types: Vec<String>,
    /// Indices (into `formal_types`) of enum-typed formals, carried from `FuncIr::formal_enums`: an enum formal's slot is plain literal-position bits, which the AOT function subset needs to distinguish from an aggregate (record) formal.
    pub formal_enums: Vec<usize>,
    /// Per-formal real-field bit ranges for record formals whose fields include IEEE-754 reals (parallel to the formals, empty elsewhere), carried from `FuncIr::arg_real_ranges`: frame slots have no type registry, so the simulator decodes those slices as IEEE-754.
    pub arg_real_ranges: Vec<Vec<(u32, u32)>>,
    /// Real-field bit ranges of record-typed local variables: (slot id, ranges), carried from `FuncIr::local_real_ranges` — a field write splices raw bits into the slot, so the runtime decodes those slices as IEEE-754 on read.
    pub local_real_ranges: Vec<(SigId, Vec<(u32, u32)>)>,
    /// Recorded interface defaults, one per formal (`None` where the formal has none). A call may omit trailing actuals whose entries are `Some`; empty means no formal carries a default.
    pub defaults: Vec<Option<Value>>,
    /// Per-formal mode (LRM 1076 §4.3), parallel to the formals. The kernel copies `inout`/`out` procedure formals' final values back to the caller's variable actual on return.
    pub modes: Vec<ArgMode>,
    /// Per-formal object class (LRM 1076 §4.3), parallel to the formals —
    /// carried from `FuncIr::classes`. A `signal`-class formal's assignments
    /// are delta-delayed updates on the actual (the kernel forwards them), so
    /// the copy-back must not write the frame image back inline.
    #[serde(default)]
    pub classes: Vec<FormalClass>,
    /// Shape-bound (unconstrained 1-D) formals, carried from [`FuncIr::hidden`] — the hidden slots their bodies address through and the fallback binding when a call node carries none.
    pub hidden: Vec<FormalShape>,
    /// Locals whose constraint reads formals (`string(1 to size)`): the recorded bit-width expressions, re-folded per call by the kernel and by const-eval (see [`FuncIr::dyn_locals`], which this carries).
    pub dyn_locals: Vec<(SigId, Expr)>,
    /// Declared `SigKind` per local, parallel to `FuncIr::locals` (whose
    /// entries ride the frame from slot `arity + 1`, hidden shape slots
    /// included at the front). Frame values carry no type metadata at
    /// runtime (the interpreter tags decoded reals on the `Value`), so the
    /// AOT backend uses this compile-time table to type local reads.
    #[serde(default)]
    pub local_kinds: Vec<SigKind>,
    /// Uplevel references in the body: (shadow slot id, enclosing flat id), carried from [`FuncIr::uplevel`]. The kernel seeds the shadow cells from the flat objects at call time and forwards writes back.
    #[serde(default)]
    pub uplevel: Vec<(SigId, SigId)>,
    /// Shared handle: the kernel can execute a body while mutably borrowing
    /// the simulator (procedure calls re-enter), and cloning stays cheap.
    #[serde(serialize_with = "serde_arc::stmt")]
    pub body: Arc<Stmt>,
}

/// The elaborated design for one top: flat signals, processes, continuous
/// assigns, and package/function bodies — what the kernel executes.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Flat {
    /// Timescale precision in fs (top module's `` `timescale ``): `%t`
    /// prints time scaled to this. Default 1 ns.
    #[serde(default = "default_flat_precision")]
    pub time_precision_fs: u64,
    pub signals: Vec<FlatSig>,
    pub procs: Vec<FlatProc>,
    pub assigns: Vec<FlatAssign>,
    pub functions: Vec<FlatFunc>,
    pub scopes: Vec<Scope>,
    pub top_scope: ScopeId,
    /// Flat signal id → per-dim (low, count) of ONE element of an
    /// array-of-array (mem) signal (see `ModuleIr::elem_dims`), for
    /// `bind_connected_port`: a port bound to a mem-word element adopts
    /// the element's index shape on its bridge (an unconstrained port
    /// records none, and the child's runtime dim reads would answer 0).
    #[serde(skip)]
    pub elem_dims: HashMap<FlatSigId, Vec<(i64, usize)>>,
    /// Flat signal id → per-dim enumeration literal lists of an
    /// enum-indexed array signal (see `ModuleIr::index_enums`): the watch
    /// element lines render the literal, not the flat integer position.
    #[serde(skip)]
    pub index_enums: HashMap<FlatSigId, Vec<Vec<String>>>,
    /// Flat signal ids of process-local variables with runtime-valued array
    /// constraints (see `ModuleIr::proc_dyn_locals`), with their remapped
    /// `(bit-width expr, init expr)`, in registration order. The simulator
    /// folds the width once at startup and re-evaluates the init over it.
    #[serde(skip)]
    pub proc_dyn_locals: Vec<(FlatSigId, Expr, Option<Expr>)>,
}

/// Elaborate `design` with `top` as the root. Params use defaults (overrides are applied per-instance during instantiation by the lowerer). Resolution seam: when elaboration meets a design unit that is not in the `Design` yet, it asks the resolver to compile/load it into `design` (e.g. by searching libraries). Returns `Ok(true)` if the unit is now available and elaboration should retry.
pub trait UnitResolver {
    fn resolve(&mut self, design: &mut Design, name: &str) -> Result<bool, String>;
    /// Produce (or reuse) a variant of `unit` (a module name, possibly `entity/arch`) re-lowered with the constant `params` overrides from an instantiation's `generic map` / `#(...)`; returns the variant module name, or `None` when unsupported (elaboration then falls back to the default-generics module). `bound` is the design-modules index of the module the instantiation resolved to — its source file disambiguates same-named entities from different files.
    fn resolve_variant(
        &mut self,
        _design: &mut Design,
        _unit: &str,
        _params: &HashMap<String, Value>,
        _bound: usize,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }
    /// Note a long-running stage for the compile watchdog between the
    /// resolver's own compile steps: one `try_elaborate` call can lower
    /// instances for minutes at census scale, and after the last on-demand
    /// compile cleared the resolver's stage the run would look silent.
    /// Default: no-op (resolvers without a watchdog).
    fn note_stage(&self, _what: &str) {}
}

/// Resolver that never loads anything (all units must be compiled up front).
struct NoResolver;

impl UnitResolver for NoResolver {
    fn resolve(&mut self, _design: &mut Design, _name: &str) -> Result<bool, String> {
        Ok(false)
    }
}

pub fn elaborate(design: &Design, top: &str) -> Result<Flat, ElabError> {
    let mut d = design.clone();
    elaborate_with(&mut d, top, &mut NoResolver)
}

/// Elaborate `top`, loading missing design units through `resolver` on demand.
pub fn elaborate_with(
    design: &mut Design,
    top: &str,
    resolver: &mut dyn UnitResolver,
) -> Result<Flat, ElabError> {
    elaborate_with_opts(design, top, resolver, true, &[])
}

/// Like [`elaborate_with`], but `register_pkg_funcs = false` skips copying all package function bodies into the result — used by `check`, which elaborates every module as a candidate top only to surface unresolved units, so the per-top O(all package bodies) clone is pure waste there.
pub fn elaborate_with_opts(
    design: &mut Design,
    top: &str,
    resolver: &mut dyn UnitResolver,
    register_pkg_funcs: bool,
    top_generics: &[(String, String)],
) -> Result<Flat, ElabError> {
    // The top itself may live in a library: resolve it before elaborating.
    // `--top lib.unit` (LRM 13.2 selected name) resolves inside `lib`; the
    // module lands on the design under its plain name, so the library prefix
    // takes no part in the module lookups below (`lib.unit/arch` likewise).
    let top_module = match top.split_once('.') {
        Some((lib, unit)) if !lib.is_empty() && !unit.is_empty() => unit,
        _ => top,
    };
    if !design.modules.iter().any(|m| m.name == top_module) {
        resolver.resolve(design, top).map_err(ElabError::Message)?;
    }
    // -g overrides re-lower the top as a generic-map variant (elab/generics.rs).
    let top = generics::apply_top_generics(design, top_module, resolver, top_generics)?;
    let mut tried: Vec<String> = Vec::new();
    loop {
        resolve_positional_params(design)?;
        bind_param_variants(design, resolver).map_err(ElabError::Message)?;
        resolver.note_stage(&format!("elaborating design {top}"));
        match try_elaborate(design, &top, register_pkg_funcs) {
            Ok(f) => {
                resolver.note_stage("");
                return Ok(f);
            }
            Err(ElabError::UnknownUnit {
                name, required_at, ..
            }) => {
                if tried.contains(&name) {
                    return Err(ElabError::Message(format!(
                        "dependency cycle involving '{name}'"
                    )));
                }
                tried.push(name.clone());
                if resolver
                    .resolve(design, &name)
                    .map_err(|e| ElabError::Message(error::with_required_at(&e, &required_at)))?
                {
                    // Resolve every other instance target that is still
                    // missing, not just this one: try_elaborate fails fast at
                    // the first unknown unit, so one unit per pass made a
                    // design with N dependency units re-walk and re-remap its
                    // whole instance tree N times (the umbrella design: 82
                    // passes, 104k process remaps for 2.7k flat processes).
                    resolve_targets::resolve_missing_instance_targets(design, resolver)?;
                    continue;
                }
                return Err(ElabError::top_unknown_unit(name, required_at));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Rewrite instance module references to generic-map variants: for every instance with constant `param_overrides` whose target module declares params, ask the resolver for a variant module re-lowered with those overrides and point the instance at it. Repeats to a fixpoint (variants may carry their own instances with overrides). Bind positional generic-map actuals (`generic map (v1, v2, …)`) by name: the k-th positional actual maps to the target module's k-th parameter in next pass round; config bindings applied during instantiation resolve in `instantiate`, which has the final child module at hand. Resolve an instantiation's target module by name. VHDL identifiers are case-insensitive (LRM 1076 §13.2): an entity declared in one file as `foo_dut` may be instantiated from another as `FOO_DUT`, so an exact miss falls back to a case-insensitive match. Exact matches win so same-named entities from different files keep their existing (first-slot) binding.
fn find_instance_target(modules: &[ModuleIr], name: &str) -> Option<usize> {
    if let Some(pos) = modules.iter().position(|m| m.name == name) {
        return Some(pos);
    }
    modules
        .iter()
        .position(|m| m.name.eq_ignore_ascii_case(name))
}

fn try_elaborate(design: &Design, top: &str, register_pkg_funcs: bool) -> Result<Flat, ElabError> {
    // The top may be a configuration declaration: elaborate its bound entity
    // with the configuration's block bindings applied at the top scope.
    let (top_id, top_cfg) = if let Some(pos) = design.modules.iter().position(|m| m.name == top) {
        (pos, None)
    } else if let Some(c) = design.configurations.get(&top.to_ascii_lowercase()) {
        let ent = c.entity.clone();
        let pos = design
            .modules
            .iter()
            .position(|m| m.name == ent || m.name.starts_with(&format!("{ent}/")))
            .ok_or_else(|| {
                ElabError::Message(format!(
                    "configuration '{top}' binds unknown entity '{ent}'"
                ))
            })?;
        (pos, Some(top.to_ascii_lowercase()))
    } else {
        return Err(ElabError::Message(format!("top module '{top}' not found")));
    };
    let mut f = Flat::default();
    let root = f.new_scope("", None);
    f.top_scope = root;
    f.instantiate(
        design,
        top_id,
        root,
        "",
        &HashMap::new(),
        &[],
        top_cfg.as_deref(),
    )?;
    f.time_precision_fs = design.modules[top_id].time_precision_fs;
    resolve_hier_in_flat(&mut f);
    if !register_pkg_funcs {
        dedup_functions(&mut f);
        return Ok(f);
    }
    register_pkg_func_bodies(design, &mut f);
    dedup_functions(&mut f);
    Ok(f)
}

#[allow(dead_code)]
fn default_flat_precision() -> u64 {
    1_000_000
}

impl Flat {
    fn new_scope(&mut self, name: &str, parent: Option<ScopeId>) -> ScopeId {
        let id = self.scopes.len() as ScopeId;
        self.scopes.push(Scope {
            name: name.to_string(),
            parent,
        });
        id
    }

    /// Instance path of a process: the enclosing module's instance prefix and the process's generate-block path (`lane_gen(0)`), dot-joined; either part may be empty.
    fn proc_scope(prefix: &str, gen_scope: &str) -> String {
        match (prefix.is_empty(), gen_scope.is_empty()) {
            (true, true) => String::new(),
            (true, false) => gen_scope.to_string(),
            (false, true) => prefix.to_string(),
            (false, false) => format!("{prefix}.{gen_scope}"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new_sig(
        &mut self,
        name: String,
        width: usize,
        kind: SigKind,
        init: Option<Value>,
        scope: ScopeId,
        signed: bool,
        origin: crate::ir::SignalOrigin,
        res_fn: Option<String>,
        is_vhdl: bool,
    ) -> FlatSigId {
        let id = self.signals.len() as FlatSigId;
        self.signals.push(FlatSig {
            name,
            width,
            kind,
            init,
            mem: None,
            signed,
            origin,
            res_fn,
            scope,
            real_ranges: Vec::new(),
            dims: Vec::new(),
            is_vhdl,
        });
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(name: &str, w: usize, kind: SigKind) -> SignalIr {
        SignalIr {
            name: name.to_string(),
            width: w,
            kind,
            init: None,
            mem: None,
            signed: false,
            res_fn: None,
            dims: Vec::new(),
            origin: crate::ir::SignalOrigin::Normal,
        }
    }

    /// top instantiates child; child.q is an output connected to top's wire w.
    fn two_module_design() -> Design {
        let mut child = ModuleIr {
            name: "child".into(),
            ports: vec![PortIr {
                name: "q".into(),
                dir: Dir::Out,
                sig: 0,
            }],
            signals: vec![sig("q", 8, SigKind::Output)],
            ..Default::default()
        };
        child.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(0),
            rhs: Expr::Lit(Value::from_u64(8, 42)),
        });
        let top = ModuleIr {
            name: "top".into(),
            signals: vec![sig("w", 8, SigKind::Wire)],
            instances: vec![InstIr {
                module: "child".into(),
                name: "u0".into(),
                param_overrides: vec![],
                conns: vec![Conn::Named("q".into(), Expr::Sig(0))],
                config: None,
                at: None,
            }],
            ..Default::default()
        };
        Design {
            modules: vec![top, child],
            top: Some("top".into()),
            packages: Default::default(),
            pkg_funcs: Default::default(),
            configurations: Default::default(),
        }
    }

    /// The `other/rtl` module the block binding swaps in: one output driven
    /// by a literal, so the elaborated scope names identify which module won.
    fn other_rtl_module() -> ModuleIr {
        let mut other = ModuleIr {
            name: "other/rtl".into(),
            params: vec![],
            ports: vec![PortIr {
                name: "q".into(),
                dir: Dir::Out,
                sig: 0,
            }],
            signals: vec![sig("q", 8, SigKind::Output)],
            assigns: vec![],
            processes: vec![],
            functions: vec![],
            instances: vec![],
            time_unit_fs: 1000,
            is_vhdl: false,
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            real_ranges: HashMap::new(),
            sig_dims_debug: None,
            time_precision_fs: 1_000_000,
        };
        other.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(0),
            rhs: Expr::Lit(Value::from_u64(8, 7)),
        });
        other
    }

    /// `configuration cfg of top` binding the `u0 : child` instance to
    /// `other(rtl)` via a block configuration.
    fn cfg_of_top() -> std::rc::Rc<crate::vhdl_lower::ConfigIr> {
        use crate::vhdl_lower::{Binding, BlockCfg, ConfigIr};
        std::rc::Rc::new(ConfigIr {
            name: "cfg".into(),
            entity: "top".into(),
            arch: None,
            blocks: vec![BlockCfg {
                path: vec!["u0".into(), "child".into()],
                all: false,
                others: false,
                binding: Binding::Entity {
                    name: "other".into(),
                    arch: Some("rtl".into()),
                    generic_map: vec![],
                    port_map: vec![],
                },
            }],
        })
    }

    #[test]
    fn configuration_as_top_applies_block_bindings() {
        // top instantiates "child" as u0; `configuration cfg of top` binds
        // `for u0 : child use entity work.other(rtl);` — elaborating the
        // configuration as top must instantiate other/rtl under u0.
        let mut d = two_module_design();
        d.modules.push(other_rtl_module());
        d.configurations.insert("cfg".into(), cfg_of_top());
        let f = elaborate(&d, "cfg").unwrap();
        let scope_names: Vec<&str> = f.scopes.iter().map(|s| s.name.as_str()).collect();
        assert!(
            scope_names.contains(&"other/rtl"),
            "block binding not applied: {:?}",
            scope_names
        );
        assert!(!scope_names.contains(&"child"), "{:?}", scope_names);
    }

    #[test]
    fn elaborates_two_level_hierarchy() {
        let d = two_module_design();
        let f = elaborate(&d, "top").unwrap();
        // The child's output port is aliased to the parent's `w` — no separate
        // u0.q flat signal is created; the child's internal assign remaps to w.
        let names: Vec<&str> = f.signals.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["w"], "{:?}", names);
        assert_eq!(f.assigns.len(), 1);
        assert!(matches!(f.assigns[0].lhs, Expr::Sig(0)));
        assert!(f.scopes.len() >= 2);
    }

    #[test]
    fn unknown_top_is_an_error() {
        let d = two_module_design();
        assert!(elaborate(&d, "nope").is_err());
    }

    #[test]
    fn unknown_child_module_is_an_error() {
        let mut d = two_module_design();
        d.modules[1].name = "renamed".into();
        assert!(elaborate(&d, "top").is_err());
    }

    #[test]
    fn child_instance_error_carries_instance_path() {
        let mut d = two_module_design();
        d.modules[0].instances[0].conns = vec![Conn::ByName("missing".into())];
        let err = elaborate(&d, "top").err().unwrap();
        let msg = err.to_string();
        assert!(
            msg.contains("while elaborating instance 'u0' of 'top'"),
            "{msg}"
        );
        assert!(msg.contains("shorthand connection '.missing'"), "{msg}");
    }

    #[test]
    fn unknown_unit_is_not_wrapped_in_context() {
        // The on-demand-resolution retry loop matches on `UnknownUnit` by
        // value, so `in_context` must leave it unwrapped.
        let mut d = two_module_design();
        d.modules[1].name = "renamed".into();
        let err = elaborate(&d, "top").err().unwrap();
        assert!(matches!(err, ElabError::UnknownUnit { .. }), "{err:?}");
    }
}
