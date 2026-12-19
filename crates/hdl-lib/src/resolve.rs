//! Unit resolution for the library manager: staged lookup (file-stem index →
//! in-memory built-ins → full parse scan of directory providers → project-root
//! search), per-library scoped resolution for `use lib.unit` clauses, and
//! candidate compilation.
//!
//! Invariants: providers are searched in registration order (user providers
//! first, built-ins last); every miss reports everything that was searched;
//! `use lib.unit` resolves inside `lib` first so other libraries cannot
//! shadow it (LRM 11.2), and `work` resolves in the file's own library
//! (LRM 13.2).

use std::path::PathBuf;

use super::LibraryManager;
use hdl_ir::Design;
use hdl_syntax::diagnostic::Diagnostic;

impl LibraryManager {
    /// Resolve `use lib.unit...` inside the named library (LRM 11.2): try
    /// that library's own files first — stem candidates, in-memory index
    /// entries, then a one-time content scan of the library — so units in
    /// other libraries (vendor trees mapped under different names, built-ins)
    /// cannot shadow it. Returns true when the unit is on the design after
    /// the scoped attempt; false means the caller should fall back to the
    /// global search (the library is unknown, or lacks the unit).
    pub(crate) fn resolve_in_library(
        &mut self,
        design: &mut Design,
        name: &str,
        lname: &str,
        lib: &str,
    ) -> Result<bool, String> {
        let Some(pi) = self
            .all_providers()
            .position(|p| p.name().eq_ignore_ascii_case(lib))
        else {
            return Ok(false);
        };
        self.ensure_stem_index();
        let stem_cands: Vec<(usize, PathBuf)> = self
            .stem_index
            .get(lname)
            .map(|v| v.iter().filter(|(i, _)| *i == pi).cloned().collect())
            .unwrap_or_default();
        let mut found = false;
        if !stem_cands.is_empty() {
            found = self.try_candidates(design, name, lname, stem_cands)?;
            // The stem hit compiled this unit's file. A package body may
            // live in a file whose stem differs from the unit name
            // (`complex_pkg_body.vhd` declares unit `complex_pkg`) — the
            // stem index cannot see it. When the compiled package still
            // holds bodiless (spec-only) subprograms, fall through to the
            // content scan so the body's file compiles too; a fully-bodied
            // package is done — scanning could only add foreign same-named
            // units. A skipped body leaves every subprogram it defines
            // bodiless (each call silently returns the default).
            if found && !self.package_needs_body(design, lname) {
                return Ok(true);
            }
        }
        self.resolve_declared_index(design, name, lname, pi, found)
    }

    /// Whether the resolved package still declares subprograms without
    /// bodies (the body file may not have been compiled yet).
    fn package_needs_body(&self, design: &Design, lname: &str) -> bool {
        design
            .packages
            .get(lname)
            .is_some_and(|p| p.functions.iter().any(|f| hdl_ir::is_bodiless(&f.body)))
    }

    /// Declared-unit-index half of [`Self::resolve_in_library`]: the
    /// eagerly-indexed in-memory entries, then a one-time content scan of
    /// the library for units whose name differs from their file name
    /// (multi-unit files). Returns the final resolution verdict.
    fn resolve_declared_index(
        &mut self,
        design: &mut Design,
        name: &str,
        lname: &str,
        pi: usize,
        stem_found: bool,
    ) -> Result<bool, String> {
        let mut found = stem_found;
        // In-memory (built-in) providers are indexed eagerly; directory
        // providers land here after their content scan below.
        self.ensure_index();
        let idx_cands: Vec<(usize, PathBuf)> = self
            .index
            .get(lname)
            .map(|v| v.iter().filter(|(i, _)| *i == pi).cloned().collect())
            .unwrap_or_default();
        if !idx_cands.is_empty() && self.try_candidates(design, name, lname, idx_cands)? {
            // An in-memory provider's full file set is known up front and
            // the entry's file compiles spec+body together — re-resolving
            // it (the scan below) re-parses built-in packages and can
            // replace the merged spec+body entry with a stub-only one, so
            // return here regardless of unit kind.
            return Ok(true);
        }
        // Last scoped chance: a unit whose name differs from its file name
        // (multi-unit files) — parse-scan this library once. When we fell
        // through from a stem hit whose package still holds bodiless
        // subprograms (a body file the stem index cannot see), compile
        // scan candidates only when unambiguous: exactly one candidate
        // not yet compiled, named after the unit (the `p_body.vhd`
        // convention). A unit with several same-named files — test
        // corpora ship dialect variants — stays as it is: compiling
        // foreign bodies into a working pool poisons overload dispatch.
        let from_incomplete_stem = stem_found && self.package_needs_body(design, lname);
        if !self.lib_scanned.contains(&pi) {
            self.scan_provider_into_index(pi);
            let scan_cands: Vec<(usize, PathBuf)> = self
                .index
                .get(lname)
                .map(|v| v.iter().filter(|(i, _)| *i == pi).cloned().collect())
                .unwrap_or_default();
            if from_incomplete_stem {
                let new_cands: Vec<_> = scan_cands
                    .iter()
                    .filter(|(_, path)| {
                        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                        !self.compiled.contains(&canon)
                    })
                    .cloned()
                    .collect();
                let stem_ok = new_cands.len() == 1
                    && new_cands[0]
                        .1
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| {
                            let s = s.to_ascii_lowercase();
                            s.starts_with(lname)
                                && s[lname.len()..]
                                    .starts_with(|c: char| !c.is_ascii_alphanumeric())
                        });
                if !stem_ok {
                    return Ok(found);
                }
                return Ok(self.try_candidates(design, name, lname, new_cands)? || found);
            }
            if !scan_cands.is_empty() && self.try_candidates(design, name, lname, scan_cands)? {
                found = true;
            }
        }
        Ok(found)
    }

    /// Library-qualified half of [`Self::resolve_opts`]: `lib.unit` (and
    /// `lib.unit/arch`) resolves inside `lib` first. Returns the base name
    /// the rest of the staged lookup keys on (the module name — the unit
    /// part — what the module-name checks and the elaborator's top lookup
    /// match) and whether resolution is already complete. When the library
    /// is unknown or lacks the unit, the plain module name falls back
    /// through the staged lookup (same fallback as `use lib.unit`), which
    /// reports everything that was searched.
    fn resolve_library_qualified(
        &mut self,
        design: &mut Design,
        base: String,
        want_arch: &Option<String>,
    ) -> Result<(String, bool), String> {
        let Some((lib, unit)) = base.split_once('.') else {
            return Ok((base, false));
        };
        if lib.is_empty() || unit.is_empty() {
            return Ok((base, false));
        }
        let (unit_name, unit_module) = match want_arch {
            Some(a) => (unit.to_string(), format!("{unit}/{a}")),
            None => (unit.to_string(), unit.to_string()),
        };
        if self.resolve_in_library(design, &unit_module, &unit_name, lib)? {
            return Ok((unit_module, true));
        }
        Ok((unit_module, false))
    }

    /// The file that defines `unit` according to the library index, if any.
    pub fn unit_file(&mut self, unit: &str) -> Option<PathBuf> {
        let lunit = unit.to_ascii_lowercase();
        self.ensure_stem_index();
        if let Some(v) = self.stem_index.get(&lunit) {
            if let Some((_, p)) = v.first() {
                return Some(p.clone());
            }
        }
        self.ensure_index();
        if let Some(v) = self.index.get(&lunit) {
            if let Some((_, p)) = v.first() {
                return Some(p.clone());
            }
        }
        self.full_scan_dir_providers();
        self.index
            .get(&lunit)
            .and_then(|v| v.first().map(|(_, p)| p.clone()))
    }

    /// `resolve` with control over the project-search fallback. Package
    /// instantiation targets (`package p is new lib.g ...`) are resolved
    /// library-only: a project-wide search would pull in unrelated same-named
    /// units from the source tree (e.g. other testbenches' fixtures).
    pub(crate) fn resolve_opts(
        &mut self,
        design: &mut Design,
        name: &str,
        allow_project_search: bool,
    ) -> Result<bool, String> {
        // VHDL instantiation module names are `entity/arch` (the IR naming);
        // the units to load are the entity's and its architectures' files, so
        // look up the entity part only. Success still requires the full
        // module on the design.
        let lname = name.to_ascii_lowercase();
        let (base, want_arch) = match lname.split_once('/') {
            Some((b, a)) => (b.to_string(), Some(a.to_string())),
            None => (lname.clone(), None),
        };
        // Library-qualified selected name `lib.unit` (`--top math.unit_tests`,
        // LRM 13.2): resolve the unit inside `lib` first. The module lands on
        // the design under its plain name — what the module-name checks below
        // and the elaborator's top lookup match — so the rest of the staged
        // lookup keys on the unit part. `lib.unit/arch` selects the
        // architecture the same way as an unqualified top.
        let (base, done) = self.resolve_library_qualified(design, base, &want_arch)?;
        if done {
            return Ok(true);
        }
        // Staged lookup: cheap file-stem index (no parsing) → in-memory
        // built-ins → full parse scan of directory providers → project search.
        self.ensure_stem_index();
        let mut stem_found = false;
        if let Some(cands) = self.stem_index.get(&base).cloned() {
            if self.progress {
                eprintln!("  resolving '{name}' via library index (file-name match)");
            }
            stem_found = self.try_candidates(design, &base, &base, cands)?;
            // Same rule as `resolve_in_library`: a stem hit on a package must
            // still consult the declared-unit index — the package body may
            // live in a file whose stem differs from the unit name.
            if stem_found && !design.packages.contains_key(&base) {
                return Ok(true);
            }
        }
        self.ensure_index();
        let candidates = self.index.get(&base).cloned();
        if candidates.is_none() {
            // Not in the stem index or the built-ins: fully scan (parse) the
            // directory providers once — needed when a unit's name differs
            // from its file name (multi-unit files).
            self.full_scan_dir_providers();
        }
        let candidates = self.index.get(&base).cloned();
        if candidates.is_none() {
            // The stem candidates already put the unit on the design (a
            // package whose body is not in any scanned file): the lookups
            // below would report not-found for the body file — keep the
            // stem resolution.
            if stem_found {
                return Ok(true);
            }
            // Out-of-the-box fallback: search the project roots (cwd, input
            // file dirs) for a file defining this unit.
            if let Some(found) = self.resolve_via_project_search(
                design,
                name,
                &base,
                want_arch.as_deref(),
                allow_project_search,
            )? {
                return Ok(found);
            }
            return Err(self.resolve_not_found_error(name));
        }
        if let Some(cands) = candidates {
            if self.try_candidates(design, &base, &base, cands)? {
                return Ok(true);
            }
            // Scan candidates all failed to compile; the stem candidates
            // still put the unit on the design.
            return Ok(stem_found);
        }
        Ok(stem_found)
    }

    /// The project-search fallback of `resolve_opts`: search the project
    /// roots for files defining the unit, compile them all (duplicates
    /// merge), and report whether the unit is on the design afterwards.
    /// Returns `None` when the search was disabled or found nothing — the
    /// caller then reports the not-found error; `Some(found)` when candidate
    /// files were compiled (even if the unit is still not available: the
    /// files' other units may be needed).
    fn resolve_via_project_search(
        &mut self,
        design: &mut Design,
        name: &str,
        base: &str,
        want_arch: Option<&str>,
        allow_project_search: bool,
    ) -> Result<Option<bool>, String> {
        if !allow_project_search {
            return Ok(None);
        }
        let paths = self.search_project(base);
        if paths.is_empty() {
            return Ok(None);
        }
        if self.search_warned.insert(name.to_ascii_lowercase()) {
            let root = self
                .search_roots
                .first()
                .map(|r| r.display().to_string())
                .unwrap_or_else(|| ".".to_string());
            self.diags.push(Diagnostic::warning(
                "W0702",
                None,
                format!(
                    "design unit '{name}' not in any library; found by searching the project ({root}) at {} — run `hdlsim init` to write hdlsim.ini so it is indexed directly next time",
                    paths[0].display()
                ),
            ));
        }
        let requester = self.current_resolve_file();
        for path in &paths {
            let text = std::fs::read_to_string(path).map_err(|e| {
                format!(
                    "cannot read source file '{}': {}; check the file argument list",
                    path.display(),
                    e
                )
            })?;
            self.compile_text(design, path, &text)?;
            if let Some(req) = &requester {
                let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                self.record_file_dep(req.clone(), canon);
            }
        }
        self.retry_pending_architectures(design, false);
        Ok(Some(self.unit_available(design, base, want_arch)))
    }

    /// The "unit not found anywhere" error of `resolve_opts`: what was
    /// searched (libraries, project roots) and the remedy.
    fn resolve_not_found_error(&self, name: &str) -> String {
        let searched = self.library_names().join(", ");
        let roots = self
            .search_roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "design unit '{}' not found (searched libraries: {}; project roots: {}) — run `hdlsim init` to index the project into hdlsim.ini, or add `-L name=path`",
            name,
            if searched.is_empty() {
                "<none>".to_string()
            } else {
                searched
            },
            if roots.is_empty() { "<none>".to_string() } else { roots }
        )
    }

    /// True when the requested unit is on the design: a package with that
    /// name, a module named `base` (entity without architecture selected), or
    /// — for `entity/arch` requests — the bound `entity/arch` module.
    fn unit_available(&self, design: &Design, base: &str, want_arch: Option<&str>) -> bool {
        if design.packages.contains_key(base) {
            return true;
        }
        match want_arch {
            Some(a) => {
                let want = format!("{base}/{a}");
                design.modules.iter().any(|m| m.name == want)
                    || design.modules.iter().any(|m| m.name == base)
            }
            None => design.modules.iter().any(|m| m.name == base),
        }
    }

    /// Try one (provider, file) candidate: compile it and check the unit is now
    /// on the design (module or package).
    fn try_one(
        &mut self,
        design: &mut Design,
        name: &str,
        lname: &str,
        pi: usize,
        path: PathBuf,
    ) -> Result<bool, String> {
        // Already compiled (possibly as another duplicate candidate): skip
        // without re-reading the file.
        let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        // Attribute the edge to the file whose resolution asked for this unit.
        let requester = self.current_resolve_file();
        let found = if self.compiled.contains(&canon) {
            design
                .modules
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(name))
                || design.packages.contains_key(lname)
        } else {
            self.try_one_compile(design, name, lname, pi, &path)?
        };
        if found {
            if let Some(req) = requester {
                self.record_file_dep(req, canon);
            }
        }
        Ok(found)
    }

    /// The compile-and-register half of `try_one`: read the candidate through
    /// its provider, compile it, and stamp the provenance maps.
    fn try_one_compile(
        &mut self,
        design: &mut Design,
        name: &str,
        lname: &str,
        pi: usize,
        path: &std::path::Path,
    ) -> Result<bool, String> {
        let text = self
            .all_providers()
            .nth(pi)
            .and_then(|p| p.read(lname, path));
        let Some(text) = text else {
            return Ok(false);
        };
        if self.progress {
            eprintln!("  compiling {} for unit '{name}'", path.display());
        }
        let lib = self
            .all_providers()
            .nth(pi)
            .map(|p| p.name().to_string())
            .unwrap_or_else(|| "work".to_string());
        let first_new_module = design.modules.len();
        self.compile_text(design, path, &text)?;
        // Record which design module this provider compiled for each entity
        // it declares (library-keyed; the directory-keyed twin is recorded in
        // compile_one for every compile path), and stamp this file's pending
        // architectures with the library. The binding step prefers the
        // sibling-directory entity, then same-library.
        for (i, m) in design.modules.iter().enumerate().skip(first_new_module) {
            self.entity_module_of
                .insert((lib.to_ascii_lowercase(), m.name.to_ascii_lowercase()), i);
            self.module_source.insert(i, path.to_path_buf());
        }
        self.stamp_pending_libs(path, &lib);
        self.retry_pending_architectures(design, false);
        Ok(design
            .modules
            .iter()
            .any(|m| m.name.eq_ignore_ascii_case(name))
            || design.packages.contains_key(lname))
    }

    fn try_candidates(
        &mut self,
        design: &mut Design,
        name: &str,
        lname: &str,
        cands: Vec<(usize, PathBuf)>,
    ) -> Result<bool, String> {
        // Compile ALL candidates (duplicate unit names across files): the last
        // package registration wins, matching the historical behavior.
        let mut found = false;
        for (pi, path) in cands {
            if self.try_one(design, name, lname, pi, path)? {
                found = true;
            }
        }
        Ok(found)
    }
}
