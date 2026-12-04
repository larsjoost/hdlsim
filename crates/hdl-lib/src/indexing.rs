//! Unit-index machinery for the library manager: the cheap file-stem index
//! (unit name == file name), the in-memory provider index, the one-time
//! parse-scan of directory providers, and the project-root fallback index.
//!
//! Invariants: indexes are built lazily once per session (`indexed`,
//! `stem_indexed`, `dir_scanned`, per-provider `lib_scanned`); declaration
//! files always sort before body files so a package body never lowers
//! before its declaration.

use hdl_syntax::expect_invariant;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::LibraryManager;
use crate::providers::UnitProvider;
use crate::{cache, providers};
use hdl_syntax::language::Language;

/// Scanned candidates for one unit, grouped as (declaration files, body
/// files) in scan order — bodies must lower after their declaration.
type UnitCandidates = HashMap<String, (Vec<(usize, PathBuf)>, Vec<(usize, PathBuf)>)>;

impl LibraryManager {
    /// Build the fallback index over the search roots (once), then look up
    /// `name`. Returns the file defining the unit, if the project has it.
    /// All project files defining `name`, declaration files first (a unit's
    /// declaration file wins over a file that only holds its body — compiling
    /// a body before its declaration lowers it without the declaration's items
    /// in scope). Duplicate unit names across files are all returned, matching
    /// the library-index behavior.
    pub(crate) fn search_project(&mut self, name: &str) -> Vec<PathBuf> {
        if self.search_index.is_none() {
            let mut idx: HashMap<String, Vec<(PathBuf, bool)>> = HashMap::new();
            for root in self.search_roots.clone() {
                for (unit, path, is_body) in providers::walk_sources_tagged(&root) {
                    let e = idx.entry(unit.to_ascii_lowercase()).or_default();
                    if is_body {
                        e.push((path, true));
                    } else {
                        e.insert(0, (path, false));
                    }
                }
            }
            self.search_index = Some(idx);
        }
        self.search_index
            .as_ref()
            .and_then(|i| i.get(&name.to_ascii_lowercase()))
            .map(|v| v.iter().map(|(p, _)| p.clone()).collect())
            .unwrap_or_default()
    }

    /// Build the unit-name → (provider, file) index by scanning all providers
    /// (once): user providers first, built-ins last. Filesystem providers are
    /// NOT parsed here — only in-memory (built-in) providers are scanned;
    /// directory providers are covered by the stem index and fully scanned
    /// (parsed) lazily on a lookup miss (`full_scan_dir_providers`).
    pub fn ensure_index(&mut self) {
        if self.indexed {
            return;
        }
        let scanned: Vec<(usize, String, PathBuf)> = self
            .all_providers()
            .enumerate()
            .filter(|(_, p)| p.source_files().is_empty()) // in-memory providers only
            .flat_map(|(i, p)| p.scan().into_iter().map(move |(u, f)| (i, u, f)))
            .collect();
        for (i, unit, file) in scanned {
            self.index
                .entry(unit.to_ascii_lowercase())
                .or_default()
                .push((i, file));
        }
        self.indexed = true;
    }

    /// Build the cheap file-stem index over filesystem providers (no parsing):
    /// `vcomponents.vhd` is assumed to define unit `vcomponents`.
    pub(crate) fn ensure_stem_index(&mut self) {
        if self.stem_indexed {
            return;
        }
        let mut per_provider: Vec<(usize, String, Vec<PathBuf>)> = Vec::new();
        for (i, p) in self.all_providers().enumerate() {
            let files = p.source_files();
            if !files.is_empty() {
                per_provider.push((i, p.name().to_string(), files));
            }
        }
        for (i, name, files) in per_provider {
            if self.progress {
                eprintln!(
                    "  indexing library '{name}': {} files (by name)",
                    files.len()
                );
            }
            for f in files {
                if let Some(stem) = f.file_stem().and_then(|s| s.to_str()) {
                    let stem = stem.to_ascii_lowercase();
                    if !stem.is_empty() {
                        self.stem_index.entry(stem).or_default().push((i, f));
                    }
                }
            }
        }
        self.stem_indexed = true;
    }

    /// Unit names of a filesystem provider's files, going through the
    /// persistent unit-index cache when enabled (see [`Self::units_in_file_cached`]).
    /// In-memory providers (no files) scan directly as before.
    fn scan_provider_tagged(&self, p: &dyn UnitProvider) -> Vec<(String, PathBuf, bool)> {
        let files = p.source_files();
        if files.is_empty() {
            return p.scan_tagged();
        }
        let mut out = Vec::new();
        for f in files {
            for (u, b) in self.units_in_file_cached(&f) {
                out.push((u, f.clone(), b));
            }
        }
        out
    }

    /// Design units of one file via the unit-index cache when enabled: the
    /// scan result is content-addressed, so the full-parse scan of a library
    /// directory is paid once per file ever — shared across managers and
    /// processes (the corpus compiles ~100 groups against the same core
    /// libraries; without the cache each group re-parses them for indexing).
    fn units_in_file_cached(&self, path: &Path) -> Vec<(String, bool)> {
        let Some(c) = self.cache.as_ref() else {
            return providers::units_in_file_tagged(path);
        };
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => return Vec::new(),
        };
        let h = cache::hash64(&text);
        if let Some(units) = c.get_units(path, h) {
            return units;
        }
        let lang = match Language::from_path(path) {
            Some(l) => l,
            None => return Vec::new(),
        };
        let units = providers::units_in_text_tagged(lang, path, &text);
        c.put_units(path, h, &units);
        units
    }

    /// Fully scan (parse) the filesystem providers once, on a lookup miss —
    /// needed when a unit's name differs from its file name (multi-unit files).
    /// Providers already content-scanned via `resolve_in_library`
    /// (`lib_scanned`) are skipped and their results are shared, so the same
    /// library is never parsed twice in one session.
    pub(crate) fn full_scan_dir_providers(&mut self) {
        if self.dir_scanned {
            return;
        }
        self.dir_scanned = true;
        let scanned: Vec<(usize, String, PathBuf, bool)> = self
            .all_providers()
            .enumerate()
            .filter(|(_, p)| !p.source_files().is_empty()) // filesystem providers
            .filter(|(i, _)| !self.lib_scanned.contains(i))
            .flat_map(|(i, p)| {
                if self.progress {
                    eprintln!("  scanning library '{}' for unit names…", p.name());
                }
                self.scan_provider_tagged(p.as_ref())
                    .into_iter()
                    .map(move |(u, f, b)| (i, u, f, b))
            })
            .collect();
        // Declaration files first: candidates are compiled in order, and a
        // package body must be lowered after its declaration is registered.
        let mut grouped: UnitCandidates = HashMap::new();
        for (i, unit, file, is_body) in scanned {
            let e = grouped.entry(unit.to_ascii_lowercase()).or_default();
            if is_body {
                e.1.push((i, file));
            } else {
                e.0.push((i, file));
            }
        }
        for (unit, (mut decls, mut bodies)) in grouped {
            decls.append(&mut bodies);
            // Extend, don't replace: `ensure_index` already put the in-memory
            // (embedded stdlib) candidates under this unit name.
            self.index.entry(unit).or_default().extend(decls);
        }
        // Everything content-scanned here also counts as scanned for the
        // per-library path.
        let n = self.all_providers().count();
        for i in 0..n {
            self.lib_scanned.insert(i);
        }
    }

    /// Parse-scan one filesystem provider's files for unit names and add the
    /// results to `index` (declarations before bodies). The per-library
    /// variant of `full_scan_dir_providers`, used by `resolve_in_library` so
    /// `use lib.unit` can look inside multi-unit files of just `lib`.
    pub(crate) fn scan_provider_into_index(&mut self, pi: usize) {
        // Collect the scan under an immutable borrow, then index mutably.
        let scanned: Vec<(String, PathBuf, bool)> = {
            let p = expect_invariant!(
                self.all_providers().nth(pi),
                "pi indexes into the same providers list"
            );
            if p.source_files().is_empty() {
                Vec::new() // in-memory providers are indexed eagerly already
            } else {
                if self.progress {
                    eprintln!("  scanning library '{}' for unit names…", p.name());
                }
                self.scan_provider_tagged(p.as_ref())
            }
        };
        // Declarations first per unit: candidates are compiled in order, and
        // a package body must be lowered after its declaration is registered
        // (same invariant as `full_scan_dir_providers`).
        let mut grouped: UnitCandidates = HashMap::new();
        for (unit, file, is_body) in scanned {
            let e = grouped.entry(unit.to_ascii_lowercase()).or_default();
            if is_body {
                e.1.push((pi, file));
            } else {
                e.0.push((pi, file));
            }
        }
        for (unit, (mut decls, mut bodies)) in grouped {
            decls.append(&mut bodies);
            self.index.entry(unit).or_default().extend(decls);
        }
        self.lib_scanned.insert(pi);
    }
}
