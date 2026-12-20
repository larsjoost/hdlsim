//! Source-file walking for library scans: filter by extension, then index
//! each file's design units. Split out of `providers` to keep both files
//! under the module-size baseline.

use std::path::{Path, PathBuf};

use crate::providers::{units_in_file, units_in_file_tagged, walk_source_files_with};

/// Does the path's extension appear in `exts`?
fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.contains(&e))
}

pub(super) fn walk(dir: &Path, exts: &[&str], out: &mut Vec<(String, PathBuf)>) {
    for p in walk_source_files_with(dir, |_, _| {}) {
        if !has_ext(&p, exts) {
            continue;
        }
        for unit in units_in_file(&p) {
            out.push((unit, p.clone()));
        }
    }
}

pub(super) fn walk_tagged(dir: &Path, exts: &[&str], out: &mut Vec<(String, PathBuf, bool)>) {
    for p in walk_source_files_with(dir, |_, _| {}) {
        if !has_ext(&p, exts) {
            continue;
        }
        for (unit, is_body) in units_in_file_tagged(&p) {
            out.push((unit, p.clone(), is_body));
        }
    }
}
