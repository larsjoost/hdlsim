//! Parameter-variant resolution: re-lowering a VHDL entity/architecture or
//! Verilog module with an instantiation's constant parameters applied,
//! registered as `<unit>#<k=v,...>` so elaboration binds generate ranges,
//! port widths, and dependent values.
//!
//! Source selection is provenance-first: the files the user actually
//! compiled (recorded per module in `module_source`) win over same-named
//! twins found by scanning library directories, whose outcome would
//! otherwise depend on directory-walk order.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::LibraryManager;
use hdl_ir::{Design, ModuleIr, Value};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::source::FileId;

struct VerilogSource {
    id: FileId,
    root: SyntaxNode,
    time_unit_fs: u64,
    time_precision_fs: u64,
}

/// Everything needed to name and look up one variant of a unit.
struct VariantKey {
    /// Lowercase entity name without the suffix.
    lname: String,
    /// Lowercase architecture name, when the unit named one.
    arch: Option<String>,
    /// `#g=..,..` suffix (items sorted for a stable key).
    suffix: String,
    /// `<lname><suffix>`.
    vbase: String,
    /// `<vbase>[/<arch>]` — the module the caller wants.
    want: String,
}

/// Split a unit name and derive its variant module names for `params`.
fn variant_key(unit: &str, params: &HashMap<String, Value>) -> VariantKey {
    let (ent, arch) = match unit.split_once('/') {
        Some((e, a)) => (e.to_string(), Some(a.to_ascii_lowercase())),
        None => (unit.to_string(), None),
    };
    let lname = ent.to_ascii_lowercase();
    // Wide values (VHDL record-literal generics) truncate to their low word
    // in `to_u64`: two distinct records sharing the low 64 bits would key
    // the same variant name and the second binding would run the first's
    // record (the checker's "expected = 64" was the wrong winner of exactly
    // this collision). Fold every bit into the key for values wider than 64
    // bits; narrow values keep the plain hex tag.
    let mut items: Vec<(String, String)> = params
        .iter()
        .map(|(k, v)| {
            let low = v.to_u64().unwrap_or(0);
            let tag = if v.bits().len() > 64 {
                use std::hash::Hasher;
                let mut h = std::collections::hash_map::DefaultHasher::new();
                h.write(&v.bits());
                format!("{low:x}~{:x}", h.finish())
            } else {
                format!("{low:x}")
            };
            (k.clone(), tag)
        })
        .collect();
    items.sort();
    let suffix = format!(
        "#{}",
        items
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let vbase = format!("{lname}{suffix}");
    let want = match &arch {
        Some(a) => format!("{vbase}/{a}"),
        None => vbase.clone(),
    };
    VariantKey {
        lname,
        arch,
        suffix,
        vbase,
        want,
    }
}

/// Canonical directory of `path` (canonicalized parent, else the raw
/// parent): CLI paths (`tb.vhd`) and search results (`./tb.vhd`) yield
/// different raw parents and must still compare equal.
fn canonical_dir(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path)
        .ok()
        .and_then(|c| c.parent().map(|d| d.to_path_buf()))
        .or_else(|| path.parent().map(|d| d.to_path_buf()))
}

/// Text of `path` when it declares an entity named `lname`.
fn declaring_entity_file(path: &Path, lname: &str) -> Option<(PathBuf, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    let declares = crate::providers::vhdl_units_in_file(path, &text)
        .iter()
        .any(|(n, b)| n.eq_ignore_ascii_case(lname) && !*b);
    declares.then(|| (path.to_path_buf(), text))
}

impl LibraryManager {
    /// Candidate files that may declare the variant's entity or hold its
    /// architectures: file-stem index, then unit-name index, then the
    /// project search — merged, because the stem index keys raw file stems
    /// and a sibling architecture file (`foo_rtl.vhd` for `foo_entity.vhd`)
    /// never matches the unit name on its own.
    fn variant_candidates(&mut self, lname: &str) -> Vec<PathBuf> {
        self.ensure_stem_index();
        let mut cands: Vec<PathBuf> = self
            .stem_index
            .get(lname)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|(_, p)| p)
            .collect();
        if cands.is_empty() {
            self.ensure_index();
            cands = self
                .index
                .get(lname)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|(_, p)| p)
                .collect();
        }
        if cands.is_empty() {
            return self.search_project(lname);
        }
        for p in self.search_project(lname) {
            if !cands.contains(&p) {
                cands.push(p);
            }
        }
        cands
    }

    /// The entity's declaration file, provenance-first: the file of the
    /// module the instantiation actually bound to (`bound`), else the file
    /// of a bare-name entity module — preferring the twin next to the bound
    /// file, since whole-tree libraries hold same-named entities from
    /// several files and stem order would pick an unrelated one (whose
    /// ports/generics differ). Returns `None` when nothing on the design
    /// carries provenance for `lname`.
    fn variant_entity_file(
        &self,
        design: &Design,
        bound: usize,
        lname: &str,
    ) -> Option<(PathBuf, String)> {
        if let Some(bpath) = self.module_source.get(&bound) {
            if let Some(found) = declaring_entity_file(bpath, lname) {
                return Some(found);
            }
        }
        // The bound module is the architecture module (`ent/arch`): its file
        // holds only the architecture, so the entity declaration lives in a
        // bare entity module's file — same provenance chain.
        let bound_dir = self
            .module_source
            .get(&bound)
            .and_then(|p| canonical_dir(p));
        let mut fallback: Option<(PathBuf, String)> = None;
        for (i, m) in design.modules.iter().enumerate() {
            if !m.name.eq_ignore_ascii_case(lname) {
                continue;
            }
            let Some(epath) = self.module_source.get(&i) else {
                continue;
            };
            let Some(found) = declaring_entity_file(epath, lname) else {
                continue;
            };
            if bound_dir.is_some() && canonical_dir(&found.0) == bound_dir {
                return Some(found);
            }
            if fallback.is_none() {
                fallback = Some(found);
            }
        }
        fallback
    }

    /// Parse the sibling architecture files (same directory as the entity
    /// declaration) into syntax roots for the variant lowering.
    fn variant_arch_roots(
        &mut self,
        epath: &Path,
        arch_files: &[(PathBuf, String)],
    ) -> Vec<SyntaxNode> {
        let edir_c = canonical_dir(epath);
        let mut roots = Vec::new();
        for (apath, atext) in arch_files {
            // Sibling files only: a same-named entity in another directory
            // must not bind its architectures to this one.
            if canonical_dir(apath) != edir_c {
                continue;
            }
            let Ok(aid) = self.db.add_file(apath.display().to_string(), atext.clone()) else {
                continue;
            };
            let aparsed = hdl_syntax::vhdl::parser::parse_file(aid, self.db.file(aid));
            roots.push(aparsed.root);
        }
        roots
    }

    /// Lower the entity file plus its architecture roots into variant
    /// modules named `<entity><suffix>[/<arch>]`.
    fn lower_variant(
        &mut self,
        design: &Design,
        epath: &Path,
        etext: String,
        arch_roots: Vec<SyntaxNode>,
        key: &VariantKey,
        params: &HashMap<String, Value>,
    ) -> Vec<ModuleIr> {
        let Ok(eid) = self.db.add_file(epath.display().to_string(), etext) else {
            return Vec::new();
        };
        let eparsed = hdl_syntax::vhdl::parser::parse_file(eid, self.db.file(eid));
        let mut lower_diags = Vec::new();
        let modules = hdl_ir::vhdl_lower::lower_entity_variant(
            &self.db,
            &mut lower_diags,
            &design.packages,
            &design.pkg_funcs,
            &design.configurations,
            &eparsed.root,
            &arch_roots,
            &key.lname,
            params,
            &key.suffix,
        );
        self.diags.extend(lower_diags);
        modules
    }
}

/// Split VHDL candidates into the entity declaration file (only when
/// provenance found none — the first candidate wins, as before) and the
/// architecture files.
fn classify_candidates(
    cands: &[PathBuf],
    lname: &str,
    ent_file: &mut Option<(PathBuf, String)>,
) -> Vec<(PathBuf, String)> {
    let mut arch_files = Vec::new();
    for path in cands {
        if !matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("vhd") | Some("vhdl")
        ) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let units = crate::providers::vhdl_units_in_file(path, &text);
        if !units.iter().any(|(n, _)| n.eq_ignore_ascii_case(lname)) {
            continue;
        }
        // `(name, false)` = entity declaration, `(name, true)` = an
        // architecture of it (see vhdl_units_in_file).
        let has_ent = units
            .iter()
            .any(|(n, b)| n.eq_ignore_ascii_case(lname) && !*b);
        if has_ent {
            if ent_file.is_none() {
                *ent_file = Some((path.clone(), text));
            }
        } else {
            arch_files.push((path.clone(), text));
        }
    }
    arch_files
}

fn parse_verilog_source(mgr: &mut LibraryManager, path: &Path) -> Result<VerilogSource, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let raw_id = mgr
        .db
        .add_file(path.display().to_string(), text)
        .map_err(|e| e.to_string())?;
    let mut macros = HashMap::new();
    let mut parse_diags = Vec::new();
    let expanded = hdl_syntax::verilog::preproc::preprocess(
        raw_id,
        mgr.db.file(raw_id),
        &mgr.incdirs,
        &mut macros,
        &mut parse_diags,
    );
    let id = mgr
        .db
        .add_file(path.display().to_string(), expanded)
        .map_err(|e| e.to_string())?;
    let parsed = hdl_syntax::verilog::parser::parse_file(id, mgr.db.file(id));
    mgr.diags.extend(parse_diags);
    mgr.diags.extend(parsed.diags);
    let ts = parsed.timescale.as_deref();
    let time_unit_fs = ts
        .map(hdl_syntax::verilog::parser::timescale_to_fs)
        .unwrap_or(1_000_000);
    let time_precision_fs = ts
        .map(hdl_syntax::verilog::parser::timescale_precision_fs)
        .unwrap_or(1_000_000);
    Ok(VerilogSource {
        id,
        root: parsed.root,
        time_unit_fs,
        time_precision_fs,
    })
}

fn lower_verilog_source(
    mgr: &mut LibraryManager,
    source: &VerilogSource,
    unit: &str,
    target: &str,
    suffix: &str,
    params: &HashMap<String, Value>,
) -> Vec<ModuleIr> {
    let mut lower_diags = Vec::new();
    let mut scope = mgr.verilog_scope.clone();
    mgr.set_stage(&format!("re-lowering {unit} (parameter variant)"));
    let modules = hdl_ir::verilog_lower::lower_file_variant_with_time_scoped(
        source.id,
        &source.root,
        &mgr.db,
        &mut lower_diags,
        source.time_unit_fs,
        source.time_precision_fs,
        &mut scope,
        target,
        suffix,
        params,
    );
    mgr.set_stage("");
    mgr.diags.extend(lower_diags);
    modules
}

fn resolve_verilog_variant(
    mgr: &mut LibraryManager,
    design: &mut Design,
    unit: &str,
    params: &HashMap<String, Value>,
    bound: usize,
) -> Result<Option<String>, String> {
    let Some(target) = design.modules.get(bound).map(|m| m.name.clone()) else {
        return Ok(None);
    };
    let key = variant_key(unit, params);
    let want = format!("{target}{}", key.suffix);
    if design.modules.iter().any(|m| m.name == want) {
        return Ok(Some(want));
    }
    let Some(path) = mgr.module_source.get(&bound).cloned() else {
        return Ok(None);
    };
    let source = parse_verilog_source(mgr, &path)?;
    let modules = lower_verilog_source(mgr, &source, unit, &target, &key.suffix, params);
    let variants: Vec<ModuleIr> = modules.into_iter().filter(|m| m.name == want).collect();
    if variants.is_empty() {
        return Ok(None);
    }
    let base = design.modules.len();
    design.modules.extend(variants);
    crate::deps::stamp_module_source(
        &mut mgr.module_source,
        base,
        design.modules.len() - base,
        &path,
    );
    Ok(Some(want))
}

/// Entry point behind `UnitResolver::resolve_variant`: build (or find) the
/// `<unit>#<k=v,...>[/<arch>]` variant for the instantiation bound to
/// `bound`, and return the variant module name.
pub(crate) fn resolve_variant(
    mgr: &mut LibraryManager,
    design: &mut Design,
    unit: &str,
    params: &HashMap<String, Value>,
    bound: usize,
) -> Result<Option<String>, String> {
    if design.modules.get(bound).is_some_and(|m| !m.is_vhdl) {
        return resolve_verilog_variant(mgr, design, unit, params, bound);
    }
    let key = variant_key(unit, params);
    if design.modules.iter().any(|m| m.name == key.want) {
        return Ok(Some(key.want));
    }
    let mut cands = mgr.variant_candidates(&key.lname);
    // The actually-bound architecture file must always be a candidate: the
    // project search may not reach it, and the sibling filter in
    // `variant_arch_roots` keeps it only when it belongs to the entity's
    // directory.
    if let Some(apath) = mgr.module_source.get(&bound) {
        if !cands.contains(apath) {
            cands.insert(0, apath.clone());
        }
    }
    let mut ent_file = mgr.variant_entity_file(design, bound, &key.lname);
    let arch_files = classify_candidates(&cands, &key.lname, &mut ent_file);
    let Some((epath, etext)) = ent_file else {
        return Ok(None);
    };
    let arch_roots = mgr.variant_arch_roots(&epath, &arch_files);
    // One variant re-lowering can lower minutes' worth of architecture
    // bodies at census scale (every constant initializer re-scanned for
    // suspending calls), off every other marked compile path — give the
    // watchdog a stage for it.
    mgr.set_stage(&format!("re-lowering {unit} (generic-map variant)"));
    let modules = mgr.lower_variant(design, &epath, etext, arch_roots, &key, params);
    mgr.set_stage("");
    if modules.is_empty() {
        return Ok(None);
    }
    design.modules.extend(modules);
    if design.modules.iter().any(|m| m.name == key.want) {
        return Ok(Some(key.want));
    }
    if key.arch.is_none() && design.modules.iter().any(|m| m.name == key.vbase) {
        return Ok(Some(key.vbase));
    }
    Ok(None)
}
