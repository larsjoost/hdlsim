//! Scope plumbing for the cross-file Verilog lowering: seeding a `Lower`
//! from a [`VerilogScope`] (packages and `pkg::`-qualified constants,
//! functions, typedefs and interface templates of previously compiled
//! files) and writing the qualified discoveries back so a later file sees
//! them. A plain (unqualified) name never crosses files.

use std::collections::{HashMap, HashSet};

use super::{Lower, VerilogScope};
use crate::ir::{FuncIr, ModuleIr};
use crate::value::Value;
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::diagnostic::Diagnostic;
use hdl_syntax::source::{FileId, SourceDb};

#[derive(Clone)]
pub(super) struct VerilogVariant {
    pub(super) target: String,
    pub(super) suffix: String,
    pub(super) overrides: HashMap<String, Value>,
}

/// Re-lower one file with constant overrides applied to `target`.
#[allow(clippy::too_many_arguments)]
pub fn lower_file_variant_with_time_scoped(
    file: FileId,
    root: &SyntaxNode,
    db: &SourceDb,
    diags: &mut Vec<Diagnostic>,
    time_unit_fs: u64,
    time_precision_fs: u64,
    scope: &mut VerilogScope,
    target: &str,
    suffix: &str,
    overrides: &HashMap<String, Value>,
) -> Vec<ModuleIr> {
    let variant = VerilogVariant {
        target: target.to_string(),
        suffix: suffix.to_string(),
        overrides: overrides.clone(),
    };
    super::lower_file_with_time_scoped_impl(
        file,
        root,
        db,
        diags,
        time_unit_fs,
        time_precision_fs,
        scope,
        Some(variant),
    )
}

/// A fresh lowerer for one file, seeded from `scope`.
pub(super) fn lowerer_from_scope<'a>(
    db: &'a SourceDb,
    diags: &'a mut Vec<Diagnostic>,
    time_unit_fs: u64,
    time_precision_fs: u64,
    scope: &VerilogScope,
) -> Lower<'a> {
    Lower {
        db,
        diags,
        time_unit_fs,
        time_precision_fs,
        names: HashMap::new(),
        local_scopes: Vec::new(),
        fn_next_slot: 0,
        fn_extra_locals: Vec::new(),
        variant: None,
        sig_types: HashMap::new(),
        sig_signed: HashMap::new(),
        types: scope.types.clone(),
        gconsts: scope.gconsts.clone(),
        packages: scope.packages.clone(),
        interfaces: scope.interfaces.clone(),
        funcs_all: scope.funcs_all.clone(),
        extra_signals: Vec::new(),
        sig_is_mem: HashSet::new(),
        extra_base: 0,
        in_function: false,
        classes: HashMap::new(),
        class_mems: HashMap::new(),
        cur_class: None,
        inst_conns: HashMap::new(),
        netres: super::netres::NetState::default(),
        udps: HashMap::new(),
        missing_ifaces: Vec::new(),
        port_ifaces: HashMap::new(),
        iface_insts: HashMap::new(),
        sig_dims: HashMap::new(),
        gen_path: Vec::new(),
    }
}

/// Bare-name aliases for package functions, so calls inside package
/// function bodies (`cnt_width` calling `idx_width`) const-evaluate.
pub(super) fn register_pkg_aliases(lx: &mut Lower) {
    let pkg_funcs: Vec<(String, FuncIr)> = lx
        .funcs_all
        .iter()
        .filter(|(k, _)| k.contains("::"))
        .flat_map(|(k, v)| {
            let bare = hdl_syntax::expect_invariant!(
                k.rsplit("::").next(),
                "rsplit always yields at least one item"
            )
            .to_string();
            v.iter().map(move |f| (bare.clone(), f.clone()))
        })
        .collect();
    for (k, v) in pkg_funcs {
        let cands = lx.funcs_all.entry(k).or_default();
        if !cands.iter().any(|c| c.name == v.name && c.args == v.args) {
            cands.push(v);
        }
    }
}

/// Write back only qualified names (`pkg::x`, `module::param`) so a plain
/// localparam of one file cannot leak into another file's scope.
pub(super) fn write_back_scope(lx: &mut Lower, scope: &mut VerilogScope) {
    scope.packages.extend(lx.packages.drain());
    // Interface templates: later files' interface-typed ports resolve
    // against the templates of previously compiled files.
    scope.interfaces.extend(lx.interfaces.drain());
    scope.missing_ifaces = std::mem::take(&mut lx.missing_ifaces);
    for (k, v) in lx.gconsts.drain() {
        if k.contains("::") {
            scope.gconsts.insert(k, v);
        }
    }
    for (k, v) in lx.funcs_all.drain() {
        if k.contains("::") {
            scope.funcs_all.insert(k, v);
        }
    }
    for (k, v) in lx.types.drain() {
        if k.contains("::") {
            scope.types.insert(k, v);
        }
    }
}
