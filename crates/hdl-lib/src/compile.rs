//! Per-file compile pipeline: preprocess (Verilog) → parse (through the
//! persistent parse cache) → lower into the design, registering everything
//! the file produced (modules, packages, pending architectures, entity
//! provenance maps, module sources).
//!
//! The parse cache is content-addressed (hash of the parsed text —
//! post-preprocessor for Verilog), so an entry survives source edits and is
//! shared across managers and processes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::scope;
use super::LibraryManager;
use crate::cache;
use hdl_ir::elab::UnitResolver;
use hdl_ir::{verilog_lower, Design};
use hdl_syntax::diagnostic::{Diagnostic, Diagnostics};
use hdl_syntax::language::Language;
use hdl_syntax::source::SourceDb;
use hdl_syntax::verilog::{parser, preproc};

impl LibraryManager {
    /// Compile one source file into `design` (at most once per session).
    pub fn compile_file(&mut self, design: &mut Design, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
        self.compile_text(design, path, &text)
    }

    /// Compile source text already in memory (e.g. from an embedded provider).
    /// The resolve-stack wrapper lives in `deps.rs` (`compile_text`).
    pub(crate) fn compile_text_inner(
        &mut self,
        design: &mut Design,
        path: &Path,
        text: &str,
    ) -> Result<(), String> {
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.compiled.insert(canon.clone()) {
            return Ok(()); // already compiled this session
        }
        // The library directory the file lives in — `work` in its context
        // clauses resolves here (LRM 13.2), before any global name match.
        let owner_lib = scope::owning_library(&self.providers, &canon);
        // VHDL: resolve the units named in context clauses (`use lib.pkg.all;`)
        // first, so their packages are on the design and visible while lowering.
        if Language::from_path(path) == Some(Language::Vhdl) {
            if let Some(w) = &self.watch {
                w.mark(format!("resolving context clauses of {}", path.display()));
            }
            self.resolve_context_clauses(design, path, text, owner_lib.as_deref())?;
        }
        let cache = self.cache.as_ref();
        if let Some(w) = &self.watch {
            w.mark(format!("lowering {}", path.display()));
        }
        compile_one(
            path,
            text,
            &self.incdirs,
            &mut self.db,
            &mut self.diags,
            design,
            cache,
            &mut self.cache_hits,
            &mut self.pending_archs,
            &mut self.entity_roots,
            &mut self.entity_maps,
            &mut self.entity_maps_by_dir,
            &mut self.file_obj_dims,
            &mut self.entity_module_by_dir,
            &mut self.entity_module_by_stem,
            &mut self.module_source,
            &mut self.verilog_scope,
        )
    }

    /// The VHDL context-clause pre-pass of `compile_text`: resolve the units
    /// named in the file's context clauses so their packages are on the
    /// design and visible while lowering. Unresolved units are recorded and
    /// warned about at the end of the batch (see
    /// `warn_unresolved_context_units`).
    fn resolve_context_clauses(
        &mut self,
        design: &mut Design,
        path: &Path,
        text: &str,
        owner_lib: Option<&str>,
    ) -> Result<(), String> {
        let id = self
            .db
            .add_file(path.display().to_string(), text.to_string())
            .map_err(|e| e.to_string())?;
        // Parse through the persistent cache when enabled, so the
        // compile pass below hits it instead of re-parsing the file.
        let (root, _parse_diags, _) =
            match cached_parse(self.cache.as_ref(), path, id, text, &mut self.cache_hits) {
                Some(t) => t,
                None => {
                    let parsed = hdl_syntax::vhdl::parser::parse_file(id, self.db.file(id));
                    store_parse(
                        self.cache.as_ref(),
                        path,
                        text,
                        &parsed.root,
                        &parsed.diags,
                        None,
                    );
                    (parsed.root, parsed.diags, None)
                }
            };
        self.resolve_library_wide_uses(design, &root)?;
        let inst_units = self.resolve_package_inst_targets(design, &root)?;
        self.resolve_context_unit_refs(design, &root, &inst_units, owner_lib)?;
        Ok(())
    }

    /// `use lib.all;` (library-wide) pulls in every unit of that library.
    /// `work` is skipped: it usually indexes the whole tree recursively,
    /// and bulk-pulling every unit destabilizes compile order when unit
    /// names collide across files (units still resolve by name on demand).
    fn resolve_library_wide_uses(
        &mut self,
        design: &mut Design,
        root: &hdl_syntax::cst::SyntaxNode,
    ) -> Result<(), String> {
        let ctx_libs = hdl_ir::vhdl_lower::context_libraries(&self.db, root);
        for lib in &ctx_libs {
            if lib == "work" {
                continue;
            }
            for unit in self.library_unit_names(lib) {
                if !design.packages.contains_key(&unit) {
                    // The units of `lib` live in `lib` — resolve there
                    // directly (falls back to the global search when the
                    // library lacks the unit file).
                    let resolved = self.resolve_in_library(design, &unit, &unit, lib)?;
                    if !resolved {
                        if let Err(e) = self.resolve(design, &unit) {
                            self.record_unresolved(&unit, e);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Package instantiation targets anywhere in the file (incl. nested
    /// in declarative parts) resolve library-only — see resolve_opts.
    /// Units the file declares itself are skipped (pass 0 lowers them,
    /// and resolving them externally could pull in a same-named unit
    /// from another file). Returns the target unit names so the
    /// `use lib.unit` pass can skip them.
    fn resolve_package_inst_targets(
        &mut self,
        design: &mut Design,
        root: &hdl_syntax::cst::SyntaxNode,
    ) -> Result<Vec<String>, String> {
        let inst_units = hdl_ir::vhdl_lower::package_inst_target_units(&self.db, root);
        let local_units = hdl_ir::vhdl_lower::declared_unit_names(&self.db, root);
        for unit in &inst_units {
            if local_units.contains(unit) {
                continue;
            }
            if let Err(e) = self.resolve_opts(design, unit, false) {
                if !self.unresolved_units.iter().any(|(u, _)| u == unit) {
                    self.unresolved_units.push((unit.clone(), e));
                }
            }
        }
        Ok(inst_units)
    }

    /// `use lib.unit` context clauses (LRM 11.2): resolve inside `lib` first
    /// so units in other libraries (vendor trees mapped under different
    /// names) cannot shadow it, falling back to the global search when `lib`
    /// is unknown or lacks the unit. Package-instantiation targets (already
    /// resolved library-only) are skipped.
    fn resolve_context_unit_refs(
        &mut self,
        design: &mut Design,
        root: &hdl_syntax::cst::SyntaxNode,
        inst_units: &[String],
        owner_lib: Option<&str>,
    ) -> Result<(), String> {
        for (unit, lib) in hdl_ir::vhdl_lower::context_unit_libs(&self.db, root) {
            if inst_units.contains(&unit) {
                continue;
            }
            // LRM 11.2: `use lib.unit` names the unit in library `lib` —
            // resolve inside `lib` first so units in other libraries
            // (vendor trees mapped under different names) cannot shadow
            // it. Falls back to the global search when `lib` is unknown
            // or lacks the unit.
            let mut resolved = false;
            if let Some(l) = &lib {
                // LRM 13.2: `work` names the library the unit is analyzed
                // into — resolve in the file's own library first, so a
                // vendor library declaring a same-named unit (indexed
                // earlier in the ini) cannot shadow it via the global
                // name match.
                let scope = if l == "work" {
                    owner_lib.unwrap_or(l)
                } else {
                    l
                };
                resolved = self.resolve_in_library(design, &unit, &unit, scope)?;
            }
            if !resolved {
                // Resolve even when a same-named unit is already on the
                // design: duplicate units across files must ALL be
                // compiled so their items merge (try_one skips
                // already-compiled candidates).
                if let Err(e) = self.resolve(design, &unit) {
                    self.record_unresolved(&unit, e);
                }
            }
        }
        Ok(())
    }
}

/// Try the persistent parse cache for `text` (as file `id`). On a hit, bumps
/// `cache_hits` and returns the decoded tree, diagnostics, and timescale.
/// Shared with the context-clause pre-pass.
pub(crate) fn cached_parse(
    cache: Option<&cache::Cache>,
    path: &Path,
    id: hdl_syntax::source::FileId,
    text: &str,
    cache_hits: &mut u64,
) -> Option<(hdl_syntax::cst::SyntaxNode, Vec<Diagnostic>, Option<String>)> {
    let c = cache?;
    let payload = c.get(path, cache::hash64(text))?;
    let mut r = cache::Cursor::new(&payload);
    let timescale = match r.u8()? {
        0 => None,
        1 => Some(String::from_utf8(r.bytes()?.to_vec()).ok()?),
        _ => return None,
    };
    let root = hdl_syntax::cst::decode_tree(id, r.bytes()?)?;
    let diags = hdl_syntax::diagnostic::decode_diags(id, r.rest())?;
    *cache_hits += 1;
    Some((root, diags, timescale))
}

/// Store a parse result in the persistent cache (best-effort).
/// Shared with the context-clause pre-pass.
pub(crate) fn store_parse(
    cache: Option<&cache::Cache>,
    path: &Path,
    text: &str,
    root: &hdl_syntax::cst::SyntaxNode,
    diags: &[Diagnostic],
    timescale: Option<&str>,
) {
    let Some(c) = cache else { return };
    let mut p = Vec::new();
    match timescale {
        None => cache::w_u8(&mut p, 0),
        Some(t) => {
            cache::w_u8(&mut p, 1);
            cache::w_bytes(&mut p, t.as_bytes());
        }
    }
    cache::w_bytes(&mut p, &hdl_syntax::cst::encode_tree(root));
    p.extend_from_slice(&hdl_syntax::diagnostic::encode_diags(diags));
    c.put(path, cache::hash64(text), &p);
}

/// Compile one source file into `design` (preprocess → parse → lower), using
/// the persistent parse cache when `cache` is Some. The cache key is the hash
/// of the text that was actually parsed (post-preprocessor for Verilog).
#[allow(clippy::too_many_arguments)]
pub fn compile_one(
    path: &Path,
    text: &str,
    incdirs: &[PathBuf],
    db: &mut SourceDb,
    diags: &mut Diagnostics,
    design: &mut Design,
    cache: Option<&cache::Cache>,
    cache_hits: &mut u64,
    pending_archs: &mut Vec<hdl_ir::vhdl_lower::PendingArch>,
    entity_roots: &mut HashMap<String, hdl_syntax::cst::SyntaxNode>,
    entity_maps: &mut HashMap<String, hdl_ir::vhdl_lower::SigMaps>,
    entity_maps_by_dir: &mut HashMap<(String, String), hdl_ir::vhdl_lower::SigMaps>,
    file_obj_dims: &mut Vec<(PathBuf, hdl_ir::vhdl_lower::ObjDims)>,
    entity_module_by_dir: &mut HashMap<(String, String), usize>,
    entity_module_by_stem: &mut HashMap<(String, String, String), usize>,
    module_source: &mut HashMap<usize, PathBuf>,
    verilog_scope: &mut verilog_lower::VerilogScope,
) -> Result<(), String> {
    let lang = Language::from_path(path)
        .ok_or_else(|| format!("unknown file extension: {}", path.display()))?;
    match lang {
        Language::Verilog => compile_verilog(
            path,
            text,
            incdirs,
            db,
            diags,
            design,
            cache,
            cache_hits,
            module_source,
            verilog_scope,
        ),
        Language::Vhdl => compile_vhdl(
            path,
            text,
            db,
            diags,
            design,
            cache,
            cache_hits,
            pending_archs,
            entity_roots,
            entity_maps,
            entity_maps_by_dir,
            file_obj_dims,
            entity_module_by_dir,
            entity_module_by_stem,
            module_source,
        ),
    }
}

/// Compile one Verilog file: preprocess (`` `include ``/macros) → parse (via
/// the parse cache) → lower with the shared `VerilogScope` (SV packages).
#[allow(clippy::too_many_arguments)]
fn compile_verilog(
    path: &Path,
    text: &str,
    incdirs: &[PathBuf],
    db: &mut SourceDb,
    diags: &mut Diagnostics,
    design: &mut Design,
    cache: Option<&cache::Cache>,
    cache_hits: &mut u64,
    module_source: &mut HashMap<usize, PathBuf>,
    verilog_scope: &mut verilog_lower::VerilogScope,
) -> Result<(), String> {
    let raw_id = db
        .add_file(path.display().to_string(), text.to_string())
        .map_err(|e| e.to_string())?;
    let mut macros = HashMap::new();
    let mut pdiags = Vec::new();
    let expanded = preproc::preprocess(raw_id, db.file(raw_id), incdirs, &mut macros, &mut pdiags);
    diags.extend(pdiags);
    let id = db
        .add_file(path.display().to_string(), expanded.clone())
        .map_err(|e| e.to_string())?;
    let (root, parse_diags, timescale) = match cached_parse(cache, path, id, &expanded, cache_hits)
    {
        Some(t) => t,
        None => {
            let parsed = parser::parse_file(id, db.file(id));
            store_parse(
                cache,
                path,
                &expanded,
                &parsed.root,
                &parsed.diags,
                parsed.timescale.as_deref(),
            );
            (parsed.root, parsed.diags, parsed.timescale)
        }
    };
    diags.extend(parse_diags);
    let time_unit_fs = timescale
        .as_deref()
        .map(parser::timescale_to_fs)
        .unwrap_or(1_000_000); // LRM default: 1 ns
    let mut lower_diags = Vec::new();
    let modules = verilog_lower::lower_file_with_time_scoped(
        id,
        &root,
        db,
        &mut lower_diags,
        time_unit_fs,
        verilog_scope,
    );
    diags.extend(lower_diags);
    let mbase = design.modules.len();
    design.modules.extend(modules);
    // Stamp each new module with its source file, like the VHDL path does.
    crate::deps::stamp_module_source(module_source, mbase, design.modules.len() - mbase, path);
    Ok(())
}

/// Compile one VHDL file: parse (via the parse cache) → lower → stamp the
/// entity/module provenance the binding steps use, then register everything
/// the file produced on the design and the manager's maps.
#[allow(clippy::too_many_arguments)]
fn compile_vhdl(
    path: &Path,
    text: &str,
    db: &mut SourceDb,
    diags: &mut Diagnostics,
    design: &mut Design,
    cache: Option<&cache::Cache>,
    cache_hits: &mut u64,
    pending_archs: &mut Vec<hdl_ir::vhdl_lower::PendingArch>,
    entity_roots: &mut HashMap<String, hdl_syntax::cst::SyntaxNode>,
    entity_maps: &mut HashMap<String, hdl_ir::vhdl_lower::SigMaps>,
    entity_maps_by_dir: &mut HashMap<(String, String), hdl_ir::vhdl_lower::SigMaps>,
    file_obj_dims: &mut Vec<(PathBuf, hdl_ir::vhdl_lower::ObjDims)>,
    entity_module_by_dir: &mut HashMap<(String, String), usize>,
    entity_module_by_stem: &mut HashMap<(String, String, String), usize>,
    module_source: &mut HashMap<usize, PathBuf>,
) -> Result<(), String> {
    let id = db
        .add_file(path.display().to_string(), text.to_string())
        .map_err(|e| e.to_string())?;
    let (root, parse_diags) = match cached_parse(cache, path, id, text, cache_hits) {
        Some((root, diags, _ts)) => (root, diags),
        None => {
            let parsed = hdl_syntax::vhdl::parser::parse_file(id, db.file(id));
            store_parse(cache, path, text, &parsed.root, &parsed.diags, None);
            (parsed.root, parsed.diags)
        }
    };
    diags.extend(parse_diags);
    let mut lower_diags = Vec::new();
    let lowered = hdl_ir::vhdl_lower::lower_file(
        id,
        &root,
        db,
        &mut lower_diags,
        1_000_000,
        &design.packages,
        &design.pkg_funcs,
        &design.configurations,
    );
    diags.extend(lower_diags);
    stamp_vhdl_provenance(
        path,
        design,
        &lowered,
        entity_module_by_dir,
        entity_module_by_stem,
        module_source,
    );
    register_vhdl_lowered(
        design,
        path,
        lowered,
        pending_archs,
        entity_roots,
        entity_maps,
        entity_maps_by_dir,
        file_obj_dims,
    );
    Ok(())
}

/// Record which module each entity in this file produced, keyed by the
/// file's source directory — sibling architectures bind to their own
/// directory's entity when several libraries (or a whole-tree `work`
/// library) declare same-named entities. The LAST same-named entity in a
/// directory wins: an architecture file compiled after several same-named
/// entities belongs to the entity closest before it (first-wins would bind
/// it to an unrelated earlier twin). Also stamps each new module with its
/// source file so variant re-lowering (generic-map overrides at
/// elaboration) re-lowers the bound module's own entity file, not a
/// stem-index twin.
fn stamp_vhdl_provenance(
    path: &Path,
    design: &Design,
    lowered: &hdl_ir::vhdl_lower::Lowered,
    entity_module_by_dir: &mut HashMap<(String, String), usize>,
    entity_module_by_stem: &mut HashMap<(String, String, String), usize>,
    module_source: &mut HashMap<usize, PathBuf>,
) {
    if let Some(dir) = std::fs::canonicalize(path)
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string()))
    {
        let base = design.modules.len();
        for (i, m) in lowered.modules.iter().enumerate() {
            let lname = m.name.to_ascii_lowercase();
            entity_module_by_dir.insert((dir.clone(), lname.clone()), base + i);
            // Sibling-file convention: `reg-b.vhd` binds to `reg.vhd`
            // even when several entities named `reg` share the dir.
            let fname = std::path::Path::new(path)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            entity_module_by_stem.insert(
                (dir.clone(), hdl_ir::vhdl_lower::stem_key(&fname), lname),
                base + i,
            );
        }
    }
    let mbase = design.modules.len();
    crate::deps::stamp_module_source(module_source, mbase, lowered.modules.len(), path);
}

/// Register what one VHDL file lowered on the design: modules, pending
/// architectures, entity roots/maps, per-file obj dims, configurations, and
/// packages (merged item-wise into the design-wide package tables).
#[allow(clippy::too_many_arguments)]
fn register_vhdl_lowered(
    design: &mut Design,
    path: &Path,
    lowered: hdl_ir::vhdl_lower::Lowered,
    pending_archs: &mut Vec<hdl_ir::vhdl_lower::PendingArch>,
    entity_roots: &mut HashMap<String, hdl_syntax::cst::SyntaxNode>,
    entity_maps: &mut HashMap<String, hdl_ir::vhdl_lower::SigMaps>,
    entity_maps_by_dir: &mut HashMap<(String, String), hdl_ir::vhdl_lower::SigMaps>,
    file_obj_dims: &mut Vec<(PathBuf, hdl_ir::vhdl_lower::ObjDims)>,
) {
    design.modules.extend(lowered.modules);
    pending_archs.extend(lowered.pending);
    for (name, root) in lowered.entity_roots {
        entity_roots.insert(name, root);
    }
    for (name, m) in lowered.entity_maps {
        entity_maps.insert(name, m);
    }
    for ((dir, name), m) in lowered.entity_maps_by_dir {
        entity_maps_by_dir.insert((dir, name), m);
    }
    file_obj_dims.push((path.to_path_buf(), lowered.obj_dims));
    for c in lowered.configurations {
        design
            .configurations
            .insert(c.name.to_ascii_lowercase(), std::rc::Rc::new(c));
    }
    register_vhdl_packages(design, lowered.packages);
}

/// Merge the file's packages into `design.packages`: `package p` and
/// `package body p` arrive as two entries with the same name — their items
/// merge instead of last-wins.
fn register_vhdl_packages(design: &mut Design, packages: Vec<hdl_ir::vhdl_lower::PackageIr>) {
    for p in packages {
        sync_pkg_funcs(design, &p);
        match design.packages.entry(p.name.clone()) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                merge_package_entry(e.get_mut(), p);
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(std::rc::Rc::new(p));
            }
        }
    }
}

/// Keep the design-wide const-eval fallback (`pkg_funcs`) in sync with
/// `design.packages`: the delta to the entry's functions is `p.functions` in
/// both the insert and the merge case. Building it here — once per package
/// arrival — replaces a per-file rebuild of the whole package closure in the
/// lowerer, which was quadratic in design size.
fn sync_pkg_funcs(design: &mut Design, p: &hdl_ir::vhdl_lower::PackageIr) {
    let funcs = std::rc::Rc::make_mut(&mut design.pkg_funcs);
    for f in &p.functions {
        funcs
            .entry(f.name.to_ascii_lowercase())
            .or_default()
            .push(std::rc::Rc::new(f.clone()));
    }
}

/// Merge a package body/second entry's items into the existing
/// `design.packages` entry.
fn merge_package_entry(
    e: &mut std::rc::Rc<hdl_ir::vhdl_lower::PackageIr>,
    p: hdl_ir::vhdl_lower::PackageIr,
) {
    let e = std::rc::Rc::make_mut(e);
    e.types.extend(p.types);
    e.consts.extend(p.consts);
    e.functions.extend(p.functions);
    e.rec_field_tys.extend(p.rec_field_tys);
    for (n, pt) in p.prot_tys {
        // Body entry (state fields + initializers) wins
        // over the declaration's.
        match e.prot_tys.iter_mut().find(|(en, _)| *en == n) {
            Some(entry) => entry.1 = pt,
            None => e.prot_tys.push((n, pt)),
        }
    }
    e.sig_types.extend(p.sig_types);
    e.sig_widths.extend(p.sig_widths);
    e.const_tys.extend(p.const_tys);
    if e.generics.is_empty() {
        e.generics = p.generics;
    }
    e.uses.extend(p.uses);
    if e.decl.is_none() {
        e.decl = p.decl;
    }
    if e.src.is_none() {
        e.src = p.src;
    }
}
