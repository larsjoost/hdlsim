//! Direct file-to-file dependency tracking (feeds `hdlsim deps --format
//! json`).
//!
//! Two edge sources are merged in [`LibraryManager::file_deps`]:
//! - resolution edges: while a file is compiled, its context clauses (and
//!   any other on-demand resolution during its lowering) pull in the files
//!   of the units it names. The `resolve_stack` attributes each such compile
//!   to the requesting file; `try_one`/`resolve_via_project_search` record
//!   the edges.
//! - instance edges, derived from the lowered design after elaboration: a
//!   module's `instances` name the units it instantiates and
//!   `module_source` maps every module back to its file.

use super::LibraryManager;
use hdl_ir::Design;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

impl LibraryManager {
    /// Compile source text already in memory (e.g. from an embedded provider).
    /// Pushes the file on the resolve stack so on-demand compiles triggered
    /// by its context clauses are attributed to it (the actual pipeline is
    /// `compile_text_inner` in `compile.rs`).
    pub fn compile_text(
        &mut self,
        design: &mut Design,
        path: &Path,
        text: &str,
    ) -> Result<(), String> {
        let canon = canon(path);
        self.resolve_stack.push(canon);
        let r = self.compile_text_inner(design, path, text);
        self.resolve_stack.pop();
        r
    }

    /// Record a direct dependency edge `from` → `to` (self-edges are dropped:
    /// a file never depends on itself).
    pub(crate) fn record_file_dep(&mut self, from: PathBuf, to: PathBuf) {
        if from != to {
            self.file_deps.entry(from).or_default().insert(to);
        }
    }

    /// The file whose compilation is innermost on the resolve stack — the
    /// one an on-demand compile should be attributed to, if any.
    pub(crate) fn current_resolve_file(&self) -> Option<PathBuf> {
        self.resolve_stack.last().cloned()
    }

    /// Every compiled file mapped to its sorted direct dependencies — the
    /// tree-ready map `hdlsim deps --format json` prints. Files with no
    /// outgoing edges appear with an empty list.
    pub fn file_deps(&self, design: &Design) -> BTreeMap<PathBuf, Vec<PathBuf>> {
        let mut edges: HashMap<PathBuf, HashSet<PathBuf>> = self.file_deps.clone();
        self.add_instance_edges(design, &mut edges);
        let mut out: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for f in &self.compiled {
            out.entry(f.clone()).or_default();
        }
        for (f, deps) in edges {
            let mut v: Vec<PathBuf> = deps.into_iter().collect();
            v.sort();
            out.entry(f).or_default().extend(v.iter().cloned());
        }
        for v in out.values_mut() {
            v.sort();
            v.dedup();
        }
        out
    }

    /// Instance edges: for every lowered module with a known source file,
    /// edge its file → the files of the modules it instantiates (`entity`
    /// part of `entity/arch` names, case-insensitive).
    fn add_instance_edges(&self, design: &Design, edges: &mut HashMap<PathBuf, HashSet<PathBuf>>) {
        let mut unit_src: HashMap<String, PathBuf> = HashMap::new();
        for (i, m) in design.modules.iter().enumerate() {
            if let Some(src) = self.module_source.get(&i) {
                unit_src
                    .entry(base_unit(&m.name))
                    .or_insert_with(|| canon(src));
            }
        }
        for (i, m) in design.modules.iter().enumerate() {
            let Some(src) = self.module_source.get(&i) else {
                continue;
            };
            let src = canon(src);
            for inst in &m.instances {
                if let Some(tgt) = unit_src.get(&base_unit(&inst.module)) {
                    if *tgt != src {
                        edges.entry(src.clone()).or_default().insert(tgt.clone());
                    }
                }
            }
        }
    }
}

/// Stamp `count` modules starting at design index `base` with their source
/// file (`module_source` backs per-file dependency edges and variant
/// re-lowering provenance).
pub(crate) fn stamp_module_source(
    module_source: &mut HashMap<usize, PathBuf>,
    base: usize,
    count: usize,
    path: &Path,
) {
    for i in 0..count {
        module_source.insert(base + i, path.to_path_buf());
    }
}

/// The unit part of a module name: `entity/arch` → `entity`, lowercased.
fn base_unit(name: &str) -> String {
    name.split('/').next().unwrap_or(name).to_ascii_lowercase()
}

/// Canonical path when it exists on disk (matches the `compiled` keys), else
/// the path unchanged.
fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}
