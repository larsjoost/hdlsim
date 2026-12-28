//! AOT binary cache: content-addressed storage of the generated Rust source
//! and the compiled binary, so an unchanged design skips rustc entirely.
//!
//! Layout under `<cache-dir>/aot/` (default `.hdlsim-cache/aot/`):
//! - `<key>.rs`  — the generated Rust source (kept for inspection)
//! - `<key>.bin` — the compiled binary
//!
//! The key hashes the generated source together with the hdlsim version,
//! the rustc version, and a CPU fingerprint. Because `-C target-cpu=native`
//! makes binaries host-specific, the CPU fingerprint prevents a shared cache
//! directory from serving a binary built for different CPU features. Any
//! source edit changes the Flat IR, which changes the generated code, which
//! changes the key — invalidation is automatic, as in the parse cache.
//!
//! Control: honors the global `--no-cache` / `--cache-dir` flags via
//! [`AotCache::from_run_options`]. With `--no-cache` the caller falls back
//! to the temp-dir path and deletes everything after the run.

use std::path::{Path, PathBuf};

pub struct AotCache {
    dir: PathBuf,
}

impl AotCache {
    /// Open the AOT cache from the global run options. `None` when
    /// `--no-cache` is set or the directory is not writable.
    pub fn from_run_options() -> Option<AotCache> {
        let ro = crate::commands::run_options();
        if ro.no_cache {
            return None;
        }
        let base = ro
            .cache_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from(".hdlsim-cache"));
        let dir = base.join("aot");
        std::fs::create_dir_all(&dir).ok()?;
        Some(AotCache { dir })
    }

    /// Cached binary path for `key`, when present.
    pub fn lookup(&self, key: &str) -> Option<PathBuf> {
        let bin = self.dir.join(format!("{key}.bin"));
        bin.is_file().then_some(bin)
    }

    /// Path where the generated Rust source for `key` is (or will be) stored.
    pub fn source_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.rs"))
    }

    /// Store the generated source and compiled binary under `key`.
    /// Atomic via tmp+rename; failures are silently ignored — the cache is
    /// an optimization, never a correctness requirement.
    pub fn store(&self, key: &str, source: &str, binary: &Path) {
        let src = self.dir.join(format!("{key}.rs"));
        put_atomic(&src, source.as_bytes());
        let bin = self.dir.join(format!("{key}.bin"));
        let tmp = bin.with_extension("tmp");
        // fs::copy (unlike read+write) preserves the executable bit.
        if std::fs::copy(binary, &tmp).is_ok() {
            let _ = std::fs::rename(&tmp, &bin);
        }
    }
}

/// Write `bytes` to `path` atomically (tmp+rename); ignore failures.
fn put_atomic(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Cache key for one generated design: FNV-1a over the hdlsim version, top
/// name, rustc version, CPU fingerprint, and the generated source itself.
pub fn cache_key(source: &str, top_name: &str) -> String {
    let mut material = String::new();
    material.push_str(env!("CARGO_PKG_VERSION"));
    material.push('\0');
    material.push_str(top_name);
    material.push('\0');
    material.push_str(&rustc_version());
    material.push('\0');
    material.push_str(&cpu_fingerprint());
    material.push('\0');
    material.push_str(source);
    format!("{:016x}", hdl_lib::cache::hash64(&material))
}

/// `rustc --version` output, fetched once per process.
fn rustc_version() -> String {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            std::process::Command::new("rustc")
                .arg("--version")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .unwrap_or_default()
        })
        .clone()
}

/// Host CPU fingerprint for `target-cpu=native` cache safety: the first
/// `model name` line of `/proc/cpuinfo` on Linux, else the compile-time
/// architecture. Fetched once per process.
fn cpu_fingerprint() -> String {
    static FP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FP.get_or_init(|| {
        #[cfg(target_os = "linux")]
        {
            if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
                for line in info.lines() {
                    if line.starts_with("model name") {
                        return line.to_string();
                    }
                }
            }
        }
        std::env::consts::ARCH.to_string()
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_changes_with_source() {
        let a = cache_key("fn main() {}", "tb");
        let b = cache_key("fn main() { println!(\"x\"); }", "tb");
        assert_ne!(a, b);
    }

    #[test]
    fn key_changes_with_top_name() {
        let a = cache_key("fn main() {}", "tb1");
        let b = cache_key("fn main() {}", "tb2");
        assert_ne!(a, b);
    }

    #[test]
    fn key_is_stable_for_same_input() {
        assert_eq!(
            cache_key("fn main() {}", "tb"),
            cache_key("fn main() {}", "tb")
        );
    }

    #[test]
    fn store_and_lookup_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("hdlsim_aot_cache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = AotCache { dir: dir.clone() };
        let fake_bin = dir.join("fake_bin");
        std::fs::write(&fake_bin, b"binary-contents").unwrap();
        cache.store("abc123", "fn main() {}", &fake_bin);
        assert!(cache.lookup("abc123").is_some());
        assert!(dir.join("abc123.rs").is_file());
        assert_eq!(
            std::fs::read(dir.join("abc123.bin")).unwrap(),
            b"binary-contents"
        );
        assert!(cache.lookup("nonexistent").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
