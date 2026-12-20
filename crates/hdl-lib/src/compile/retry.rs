//! Retry path for cross-file SystemVerilog interfaces: a file lowered OK but
//! referenced interface templates no compiled file provides (the vendor XPM
//! `xpm_fifo.sv` uses the busdef interfaces). Resolve each name as a design
//! unit, compile its file, and re-lower the file with the templates present.
//! The retry produces the file's real diagnostics.

use std::path::Path;

use super::LibraryManager;
use hdl_ir::Design;

impl LibraryManager {
    /// Compile the defining files of the last lowering's missing interface
    /// templates and re-lower. Returns `Some(())` when the retry ran — its
    /// result is the file's verdict, so the caller returns immediately.
    ///
    /// The re-lower always runs: with the templates compiled it produces the
    /// file's clean lowering; when a defining file cannot be found (the
    /// interface library is not mapped), it still reports the file's real
    /// diagnostics and registers its modules — an unresolved interface must
    /// fail loudly, never silently drop the file from the design.
    pub(super) fn retry_missing_ifaces(
        &mut self,
        canon: &Path,
        path: &Path,
        text: &str,
        design: &mut Design,
        lowered_ok: bool,
    ) -> Result<Option<()>, String> {
        let missing = std::mem::take(&mut self.verilog_scope.missing_ifaces);
        if !lowered_ok || missing.is_empty() {
            return Ok(None);
        }
        for name in &missing {
            if self.verilog_scope.interfaces.contains_key(name) {
                continue;
            }
            let Some(p) = self.unit_file(name) else {
                continue;
            };
            let Ok(dep_text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let dep_canon = std::fs::canonicalize(&p).unwrap_or_else(|_| p.to_path_buf());
            self.record_file_dep(canon.to_path_buf(), dep_canon);
            self.compile_text(design, &p, &dep_text)?;
        }
        self.compiled.remove(canon);
        if let Some(w) = &self.watch {
            w.mark(format!("re-lowering {}", path.display()));
        }
        self.compile_one_with(path, text, design, true)?;
        Ok(Some(()))
    }
}
