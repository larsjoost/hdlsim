//! # hdl-lib
//!
//! Library manager: named logical libraries mapped to directories, automatic
//! dependency search across multiple libraries, on-demand compilation, and an
//! in-session compile cache.
//!
//! Pipeline position: between `hdl-syntax` (parsing) and `hdl-ir` (elaboration).
//! It owns the `SourceDb`, accumulates a `Design` by compiling files on demand,
//! and plugs into elaboration via [`hdl_ir::elab::UnitResolver`].
//!
//! Extension seam: [`providers`] — a library is anything implementing
//! `trait UnitProvider` (filesystem dir, built-in `std`/`ieee`; later zip or
//! remote providers). Resolution code never changes when a provider is added.
//!
//! Invariants:
//! - Resolution order is deterministic: providers are searched in the order
//!   they were added (`work` first by convention). Every miss reports everything
//!   that was searched.
//! - Each source file is compiled at most once per session (the `compiled`
//!   cache), so dependency cycles surface as "not found"/cycle errors instead
//!   of re-parsing.
//! - Diagnostics accumulate in one `Diagnostics` list with source spans.

pub mod builtin;
pub mod bundle;
pub mod cache;
mod compile;
mod config;
mod deps;
pub mod doctor;
mod indexing;
mod pkgmerge;
pub mod providers;
mod resolve;
mod scope;
mod variant;
mod watch;

pub use config::parse_library_config;
pub use watch::set_progress_interval;

use hdl_ir::elab::UnitResolver;
use hdl_ir::verilog_lower;
use hdl_ir::Design;
use hdl_syntax::diagnostic::{Diagnostic, Diagnostics};
use hdl_syntax::source::SourceDb;
use providers::{DirProvider, UnitProvider};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use watch::{watchdog_interval, CompileWatch};

/// The library manager: providers (search path) + compile pipeline + cache.
pub struct LibraryManager {
    providers: Vec<Box<dyn UnitProvider>>,
    /// Built-in `std`/`ieee` providers, always searched *after* user providers
    /// so user mappings override them.
    builtins: Vec<Box<dyn UnitProvider>>,
    incdirs: Vec<PathBuf>,
    db: SourceDb,
    diags: Diagnostics,
    /// unit name → (provider index, source file) candidates, in search order.
    /// The index counts into `providers` then `builtins` (see `all_providers`).
    /// Only in-memory (built-in) providers are scanned eagerly; filesystem
    /// providers land here via `full_scan_dir_providers` on a lookup miss.
    index: HashMap<String, Vec<(usize, PathBuf)>>,
    indexed: bool,
    /// Cheap unit index from file stems (unit name == file name, the common
    /// case) over filesystem providers — built without parsing any file.
    stem_index: HashMap<String, Vec<(usize, PathBuf)>>,
    stem_indexed: bool,
    /// Filesystem providers whose units were parse-scanned into `index` by
    /// `resolve_in_library` (one-time, per provider).
    lib_scanned: HashSet<usize>,
    /// Whether filesystem providers have been fully scanned (parsed) yet.
    dir_scanned: bool,
    /// Print indexing/resolution progress to stderr (`--progress`).
    progress: bool,
    /// Watchdog for long compile stages (`--progress-sec`): a thread
    /// printing "still <stage> for Ns" when one stage outlives the interval.
    watch: Option<CompileWatch>,
    /// Canonical paths already compiled this session.
    compiled: HashSet<PathBuf>,
    /// Persistent parse cache (`.hdlsim-cache/`); None unless enabled.
    cache: Option<cache::Cache>,
    /// Parse-cache hits this session.
    cache_hits: u64,
    /// VHDL architectures whose entity was not in the same file; re-bound
    /// design-wide once all known files are lowered (see `compile_files`).
    pending_archs: Vec<hdl_ir::vhdl_lower::PendingArch>,
    /// Entity name → root of the file that declared it, so pending
    /// architectures can inherit the entity's context clauses (LRM §13.3).
    entity_roots: HashMap<String, hdl_syntax::cst::SyntaxNode>,
    /// Entity name → signal maps + entity-declarative items, so pending
    /// architectures (entity in another file) see the entity's scope.
    entity_maps: HashMap<String, hdl_ir::vhdl_lower::SigMaps>,
    /// (source directory, lowercase entity name) → signal maps; disambiguates
    /// same-named entities from different directories (sibling binding).
    entity_maps_by_dir: HashMap<(String, String), hdl_ir::vhdl_lower::SigMaps>,
    /// Per-file lower-side object dims (constant/generic name → array
    /// dims [(low, size), …]), retained for `--dump-maps` diagnosis dumps.
    file_obj_dims: Vec<(PathBuf, hdl_ir::vhdl_lower::ObjDims)>,
    /// `use`d library units that failed to resolve while compiling a file:
    /// (unit name, resolve error). Warned about at the end of `compile_files`
    /// if still unresolved (a later explicit file may still provide them).
    unresolved_units: Vec<(String, String)>,
    /// (library, entity name) → index in `design.modules` of the module that
    /// library compiled for that entity. Architectures bind to their own
    /// library's entity when several libraries declare the same name.
    entity_module_of: HashMap<(String, String), usize>,
    /// (canonical source directory, entity name) → module index. Whole-tree
    /// libraries (`work = .`) hold same-named entities from several
    /// directories; sibling files (same dir) belong together.
    entity_module_by_dir: HashMap<(String, String), usize>,
    /// (canonical dir, file-stem key, entity name) → module index. Pins an
    /// architecture file to its own entity when several same-named entities
    /// share one directory (`reg-b.vhd` ↔ `reg.vhd`), see [`stem_key`].
    entity_module_by_stem: HashMap<(String, String, String), usize>,
    /// A `compile_files` batch is running: context-clause resolves triggered
    /// by one file must not bind cross-file architectures yet — the
    /// provenance maps only cover the files compiled so far. Binding waits
    /// for the batch's final pass.
    batch: bool,
    /// design-modules index → source file that lowered it. Variant
    /// re-lowering starts from the bound module's own file so same-named
    /// entities from other files (stem-index twins) cannot be picked.
    module_source: HashMap<usize, PathBuf>,
    /// Project roots searched on a resolve miss (cwd, dirs of input files):
    /// the "out of the box" fallback when no library maps the unit.
    search_roots: Vec<PathBuf>,
    /// Lazily built unit → file index over `search_roots` (built on first miss).
    search_index: Option<HashMap<String, Vec<(PathBuf, bool)>>>,
    /// Units already reported as found-by-search (warn once per unit).
    search_warned: HashSet<String>,
    /// Files currently being compiled, innermost last: context-clause
    /// resolution attributes each on-demand compile to the requesting file
    /// (see `deps.rs`).
    resolve_stack: Vec<PathBuf>,
    /// Direct file-to-file dependency edges recorded during resolution:
    /// the requesting file → each file compiled to provide a unit it named.
    file_deps: HashMap<PathBuf, HashSet<PathBuf>>,
    /// Cross-file Verilog library state: SV packages and their `pkg::`-qualified
    /// constants/functions from all Verilog files compiled so far.
    verilog_scope: verilog_lower::VerilogScope,
}

impl LibraryManager {
    pub fn new() -> LibraryManager {
        LibraryManager {
            providers: Vec::new(),
            builtins: builtin::stdlib_providers(),
            incdirs: Vec::new(),
            db: SourceDb::new(),
            diags: Diagnostics::new(),
            index: HashMap::new(),
            indexed: false,
            stem_index: HashMap::new(),
            stem_indexed: false,
            lib_scanned: HashSet::new(),
            dir_scanned: false,
            progress: false,
            watch: None,
            compiled: HashSet::new(),
            cache: None,
            cache_hits: 0,
            pending_archs: Vec::new(),
            entity_roots: HashMap::new(),
            entity_maps: HashMap::new(),
            entity_maps_by_dir: HashMap::new(),
            file_obj_dims: Vec::new(),
            entity_module_of: HashMap::new(),
            entity_module_by_dir: HashMap::new(),
            entity_module_by_stem: HashMap::new(),
            batch: false,
            module_source: HashMap::new(),
            unresolved_units: Vec::new(),
            search_roots: Vec::new(),
            search_index: None,
            search_warned: HashSet::new(),
            resolve_stack: Vec::new(),
            file_deps: HashMap::new(),
            verilog_scope: verilog_lower::VerilogScope::default(),
        }
    }

    /// Add a project root that is searched (recursively, once) when a design
    /// unit is not found in any registered library. Hidden directories,
    /// `target`, `node_modules` and `.hdlsim-cache` are skipped.
    pub fn add_search_root(&mut self, p: impl Into<PathBuf>) {
        let p = p.into();
        if !self.search_roots.contains(&p) {
            self.search_roots.push(p);
        }
    }

    /// Enable the persistent parse cache in `c`.
    pub fn enable_cache(&mut self, c: cache::Cache) {
        self.cache = Some(c);
    }

    /// Enable the cache from explicit options (`--no-cache`,
    /// `--cache-dir`); library users opt in via
    /// [`LibraryManager::enable_cache`] with a hand-built [`cache::Cache`].
    pub fn use_cache_options(&mut self, no_cache: bool, dir: Option<PathBuf>) {
        self.cache = cache::Cache::from_options(no_cache, dir);
    }

    /// Parse-cache hits this session.
    pub fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    /// Per-entity lower-side signal maps retained during compilation
    /// (`SigId`s are module-relative); consumed by `hdlsim ir --dump-maps`.
    pub fn entity_maps(&self) -> &HashMap<String, hdl_ir::vhdl_lower::SigMaps> {
        &self.entity_maps
    }

    /// Per-file lower-side object dims (constant/generic name → array dims)
    /// retained during compilation; consumed by `hdlsim ir --dump-maps`.
    pub fn file_obj_dims(&self) -> &[(PathBuf, hdl_ir::vhdl_lower::ObjDims)] {
        &self.file_obj_dims
    }

    /// Add a provider at the end of the search path.
    pub fn add_provider(&mut self, p: Box<dyn UnitProvider>) {
        self.providers.push(p);
        self.indexed = false;
    }

    /// Add a named filesystem library directory (Verilog + VHDL sources).
    pub fn add_library_dir(&mut self, name: &str, path: &Path) {
        self.add_provider(Box::new(DirProvider::mixed(name, path)));
        self.lib_scanned.clear();
    }

    /// Add a "library root" (e.g. `$XILINX_VIVADO/data/vhdl/src`): each
    /// immediate subdirectory containing sources becomes a logical library
    /// named after the subdir.
    pub fn add_lib_root(&mut self, root: &Path) {
        for (name, dir) in providers::lib_root_libraries(root) {
            self.add_library_dir(&name, &dir);
        }
    }

    /// True if a provider (library) with this name is registered.
    pub fn has_library(&self, name: &str) -> bool {
        self.all_providers()
            .any(|p| p.name().eq_ignore_ascii_case(name))
    }

    /// All design-unit names provided by the library `lib` (for library-wide
    /// `use lib.all;` clauses).
    pub fn library_unit_names(&mut self, lib: &str) -> Vec<String> {
        self.ensure_index();
        let mut out: Vec<String> = Vec::new();
        for p in self.all_providers() {
            if p.name().eq_ignore_ascii_case(lib) {
                for (u, _) in p.scan() {
                    if !out.contains(&u) {
                        out.push(u);
                    }
                }
            }
        }
        out
    }

    /// Add an include search directory for `` `include ``.
    pub fn add_incdir(&mut self, path: PathBuf) {
        self.incdirs.push(path);
    }

    /// Library names in search order (for diagnostics): user providers first,
    /// then the built-in `std`/`ieee`.
    pub fn library_names(&self) -> Vec<&str> {
        self.providers
            .iter()
            .chain(self.builtins.iter())
            .map(|p| p.name())
            .collect()
    }

    pub fn db(&self) -> &SourceDb {
        &self.db
    }

    pub fn diags(&self) -> &Diagnostics {
        &self.diags
    }

    pub fn diags_mut(&mut self) -> &mut Diagnostics {
        &mut self.diags
    }

    pub fn take_db(&mut self) -> SourceDb {
        std::mem::take(&mut self.db)
    }

    pub fn take_diags(&mut self) -> Diagnostics {
        std::mem::take(&mut self.diags)
    }

    /// Load a library config file (`hdlsim.ini`, modelsim.ini-style):
    /// a `[Library]` section with `name = path` lines, or bare `name = path`
    /// lines. Paths are relative to the config file's directory.
    pub fn load_config(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        for (name, libpath) in parse_library_config(&text, base) {
            self.add_library_dir(&name, &libpath);
        }
        Ok(())
    }

    /// All providers as `(library name, [(unit, file)])` — used by
    /// project-file generation to describe the full library contents.
    pub fn scan_libraries(&self) -> Vec<(String, Vec<(String, PathBuf)>)> {
        self.providers
            .iter()
            .chain(self.builtins.iter())
            .map(|p| (p.name().to_string(), p.scan()))
            .collect()
    }

    /// All providers in search order: user providers first, built-ins last.
    fn all_providers(&self) -> impl Iterator<Item = &Box<dyn UnitProvider>> {
        self.providers.iter().chain(self.builtins.iter())
    }

    /// Enable/disable `--progress` output on stderr. Arming it also starts
    /// the compile watchdog (the "still lowering <file> for Ns" heartbeat,
    /// [`CompileWatch`]) at the `--progress-sec` interval when given, else at
    /// the 5 s default: a run whose compile/elaborate phases go quiet for
    /// minutes must say what it is lowering instead of looking hung. The
    /// watchdog runs whenever an interval is armed — including an explicit
    /// `--progress-sec` without `--progress` (per-unit progress lines stay
    /// off then; only the heartbeat prints).
    pub fn set_progress(&mut self, on: bool) {
        self.progress = on;
        if let Some(mut w) = self.watch.take() {
            w.end();
        }
        self.watch = CompileWatch::start(watchdog_interval(on));
    }

    /// Note a long-running stage for the compile watchdog between the
    /// manager's own marked steps ("elaborating design <top>"); an empty
    /// string clears the note. No-op without an armed watchdog.
    pub fn set_stage(&self, what: &str) {
        if let Some(w) = &self.watch {
            w.mark(what.to_string());
        }
    }

    /// Canonical paths of all files compiled this session, sorted — the
    /// transitive dependency closure of everything compiled so far (used by
    /// `hdlsim deps`).
    pub fn compiled_files(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.compiled.iter().cloned().collect();
        v.sort();
        v
    }

    /// Record a unit-resolution failure once (the same unit can fail from
    /// several files; the report lists every distinct unit).
    fn record_unresolved(&mut self, unit: &str, e: String) {
        if !self.unresolved_units.iter().any(|(u, _)| u == unit) {
            self.unresolved_units.push((unit.to_string(), e));
        }
    }

    /// Compile a list of explicit files (e.g. the CLI's file arguments).
    /// After all files are lowered, architectures whose entity lives in
    /// another file are bound design-wide (regardless of file order);
    /// architectures still naming an unknown entity produce E0401.
    pub fn compile_files(&mut self, design: &mut Design, paths: &[PathBuf]) {
        // Compile Verilog files that declare a `package` first, so `pkg::name`
        // references resolve no matter what order the files were given in.
        // Likewise VHDL package declarations before package bodies, so a body
        // in its own file sees the declaration's types/constants.
        // Cross-file architecture binding defers to the final pass: with the
        // batch still running, a file's context-clause resolves must not bind
        // pending architectures against incomplete provenance (later files
        // may declare another same-named entity).
        self.batch = true;
        let (pkgs, rest) = scope::package_files_first(paths);
        for p in pkgs.into_iter().chain(rest) {
            // The directory of an explicitly compiled file is a project root
            // for the out-of-the-box fallback search.
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() {
                    self.add_search_root(parent.to_path_buf());
                }
            }
            if let Err(e) = self.compile_file(design, p) {
                self.diags.push(Diagnostic::error(
                    "E0501",
                    None,
                    format!("{}: {e}", p.display()),
                ));
            }
        }
        self.batch = false;
        // A pending architecture's entity may live in a tree file that was
        // never named on the command line (the split `_entity.vhd`/
        // `_behavior.vhd` testbench convention): resolve the pending
        // entities through the same on-demand lookup elaboration uses, so
        // the re-bind below can bind them. A miss leaves the architecture
        // pending for the re-bind to report with the E0401 caret.
        self.resolve_pending_arch_entities(design);
        self.retry_pending_architectures(design, true);
        self.warn_unresolved_context_units(design);
    }

    /// Warn about `use`d library units that could not be resolved anywhere.
    /// A warning, not an error: the design may still elaborate fine if the
    /// unit is never actually referenced.
    fn warn_unresolved_context_units(&mut self, design: &Design) {
        let pending = std::mem::take(&mut self.unresolved_units);
        for (unit, msg) in pending {
            // A file compiled later in the list may have provided it.
            if design.packages.contains_key(&unit) {
                continue;
            }
            self.diags.push(Diagnostic::warning(
                "W0501",
                None,
                format!("`use` of unresolved library unit '{unit}' has no effect: {msg}"),
            ));
        }
    }

    /// Resolve the entities of still-pending architectures through the
    /// on-demand unit lookup ([`UnitResolver::resolve`]), so an architecture
    /// whose entity lives in an unnamed tree file binds the way an
    /// elaboration-resolved instance does.
    fn resolve_pending_arch_entities(&mut self, design: &mut Design) {
        if self.pending_archs.is_empty() {
            return;
        }
        let mut names: Vec<String> = Vec::new();
        for p in &self.pending_archs {
            let name = p.entity_name(&self.db);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        for name in names {
            // A miss is not an error here: the caller's re-bind reports the
            // still-unknown entity with the E0401 caret, and resolve's own
            // not-found string would only duplicate it.
            let _ = self.resolve(design, &name);
        }
    }

    /// Re-bind deferred architectures against the design-wide module list.
    /// With `emit_errors`, still-unknown entities produce E0401; otherwise the
    /// architectures stay pending (e.g. while elaboration resolves more units).
    fn retry_pending_architectures(&mut self, design: &mut Design, emit_errors: bool) {
        if self.pending_archs.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_archs);
        let mut lower_diags = Vec::new();
        let mut bound_sources: Vec<(usize, PathBuf)> = Vec::new();
        // This re-lowering path bypasses `compile_text`'s stage marks, and a
        // pending body can lower for minutes at census scale — it needs the
        // watchdog's "what is the pipeline doing" note like every other stage.
        if let Some(w) = &self.watch {
            w.mark(format!(
                "lowering {} pending architecture(s)",
                pending.len()
            ));
        }
        let still = hdl_ir::vhdl_lower::lower_pending_architectures(
            &self.db,
            &mut lower_diags,
            &design.packages,
            &design.pkg_funcs,
            &design.configurations,
            &mut design.modules,
            pending,
            emit_errors,
            // Mid-batch retries (context-clause resolves) must not bind
            // against incomplete provenance; only the final batch pass and
            // single-file compile paths bind eagerly.
            !self.batch,
            &self.entity_roots,
            &self.entity_maps,
            &self.entity_maps_by_dir,
            &self.entity_module_of,
            &self.entity_module_by_dir,
            &self.entity_module_by_stem,
            &mut bound_sources,
        );
        self.diags.extend(lower_diags);
        // Stamp provenance for the bound-architecture modules. Variant
        // re-lowering resolves its source files from these entries; without
        // one, a same-named unit from a library scan can win by walk order
        // and an explicitly-passed file is silently overridden.
        for (i, path) in bound_sources {
            self.module_source.insert(i, path);
        }
        self.pending_archs = still;
        if let Some(w) = &self.watch {
            w.clear();
        }
    }

    /// Stamp pending architectures whose source file is `path` with the
    /// library that just compiled it (`UnitProvider::name()`), so the binding
    /// step can pick the entity from that library.
    fn stamp_pending_libs(&mut self, path: &Path, lib: &str) {
        for p in self.pending_archs.iter_mut() {
            if p.lib.is_some() {
                continue;
            }
            let fid = p.root.span().file;
            let from_here = {
                let f = self.db.file(fid);
                Path::new(f.name()) == path
            };
            if from_here {
                p.lib = Some(lib.to_string());
            }
        }
    }
}

impl Default for LibraryManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LibraryManager {
    fn drop(&mut self) {
        if let Some(mut w) = self.watch.take() {
            w.end();
        }
    }
}

/// On-demand dependency resolution for elaboration: find the unit in the
/// indexed libraries, compile its file, and report what was searched on a miss.
impl UnitResolver for LibraryManager {
    fn note_stage(&self, what: &str) {
        self.set_stage(what);
    }

    /// VHDL `generic map` variant: re-lower the entity (and its architectures,
    /// including ones split into sibling `*_behavior.vhd`/`*_rtl.vhd` files)
    /// with the constant overrides applied, registered as `<entity>#<k=v,...>`
    /// modules, so elaboration binds the child's generics (generate ranges,
    /// port widths, ...). `unit` may be `entity` or `entity/arch`.
    fn resolve_variant(
        &mut self,
        design: &mut Design,
        unit: &str,
        params: &HashMap<String, hdl_ir::Value>,
        bound: usize,
    ) -> Result<Option<String>, String> {
        variant::resolve_variant(self, design, unit, params, bound)
    }

    fn resolve(&mut self, design: &mut Design, name: &str) -> Result<bool, String> {
        self.resolve_opts(design, name, true)
    }
}

#[cfg(test)]
mod tests;
