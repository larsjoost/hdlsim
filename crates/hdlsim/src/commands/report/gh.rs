//! `gh` CLI plumbing for the issue reporter: base64 staging, gist upload,
//! and PATH lookup. No token is ever read or logged — the `gh` CLI does the
//! authenticated calls with its own auth.

use std::path::PathBuf;
use std::process::Command;

/// Tiny base64 (standard alphabet) encoder — avoids a new dependency.
pub(crate) fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Where the base64 bundle is staged before `gh gist create`. The file name
/// matters: `gh gist create <file>` names the gist file after the local
/// basename, and the issue body links `{gist}/raw/hdlsim-repro.tar.b64`, so
/// the staged name must be exactly `hdlsim-repro.tar.b64`.
pub(crate) fn gist_staging_path() -> PathBuf {
    std::env::temp_dir()
        .join(format!("hdlsim-gist-{}", std::process::id()))
        .join("hdlsim-repro.tar.b64")
}

/// The visibility flag for `gh gist create`: secret gists are the default
/// and gh has NO `--secret` flag (passing it fails with "unknown flag:
/// --secret", which used to make every upload fail), so `--public` is only
/// passed when explicitly requested.
pub(crate) fn gist_public_arg(public: bool) -> Option<&'static str> {
    public.then_some("--public")
}

/// Upload the bundle (base64) as a gist via the `gh` CLI; `Ok(url)` on success,
/// `Err(reason)` with gh's stderr on failure. Secret (unlisted) by default;
/// set HDLSIM_REPORT_GIST=public for a public gist. Gist files are
/// size-limited, so the base64 form is capped at 8 MB.
pub(crate) fn upload_gist(tar: &[u8], title: &str) -> Result<String, String> {
    const GIST_B64_CAP: usize = 8 * 1024 * 1024;
    let gh = which("gh").ok_or_else(|| "the `gh` CLI was not found on PATH".to_string())?;
    let b64tar = b64(tar);
    if b64tar.len() > GIST_B64_CAP {
        return Err(format!(
            "bundle too large for a gist ({} bytes base64, cap {GIST_B64_CAP})",
            b64tar.len()
        ));
    }
    let path = gist_staging_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(&path, &b64tar).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let public = matches!(
        std::env::var("HDLSIM_REPORT_GIST").as_deref(),
        Ok("public") | Ok("1")
    );
    let mut cmd = Command::new(gh);
    cmd.arg("gist")
        .arg("create")
        .arg("--desc")
        .arg(format!("hdlsim reproducer bundle — {title}"));
    if let Some(flag) = gist_public_arg(public) {
        cmd.arg(flag);
    }
    cmd.arg(&path);
    let out = cmd.output().map_err(|e| format!("cannot run `gh`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`gh gist create` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
    // Accept github.com and GitHub Enterprise gist hosts (gist.<host>/...).
    if url.starts_with("https://gist.") {
        Ok(url)
    } else {
        Err(format!("unexpected `gh gist create` output: {url}"))
    }
}

pub(crate) fn which(prog: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(prog))
            .find(|p| p.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gist_upload_uses_valid_gh_flags_and_staging_name() {
        // `gh gist create` has no `--secret` flag (secret is the default) —
        // passing it made every upload fail with "unknown flag: --secret", so
        // issues were filed with no bundle attached (issue #113).
        assert_eq!(gist_public_arg(false), None);
        assert_eq!(gist_public_arg(true), Some("--public"));
        let p = gist_staging_path();
        // The gist file takes the local basename; the issue body links
        // `{gist}/raw/hdlsim-repro.tar.b64`, so the staged name must match.
        assert_eq!(p.file_name().unwrap(), "hdlsim-repro.tar.b64");
    }

    #[test]
    fn b64_matches_rfc4648_vectors() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foob"), "Zm9vYg==");
        assert_eq!(b64(b"fooba"), "Zm9vYmE=");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
    }
}
