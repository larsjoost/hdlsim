//! `--report <msg>` — when a command fails, file a GitHub issue with the
//! reproducer bundle uploaded as a gist and linked from the issue body.
//! Strictly opt-in per invocation; `--report-dry-run` prints the issue without
//! uploading. The upload goes through the `gh` CLI (its own auth, e.g.
//! `gh auth login` or `GITHUB_TOKEN`); the token is never read, logged, or
//! embedded by hdlsim itself.

use super::bundle::build_bundle_entries;
use super::CommonOpts;
use hdl_lib::bundle::{write_tar, BundleEntry};
use std::path::PathBuf;
use std::process::Command;

mod gh;

use gh::{upload_gist, which};

mod issue;

use issue::{compose_issue, floor_char_boundary, BundleRef};

/// Default issue repository (override with `HDLSIM_ISSUE_REPO=owner/repo`).
const DEFAULT_REPO: &str = "larsjoost/hdlsim";

pub struct ReportRequest {
    pub message: String,
    pub dry_run: bool,
}

/// Pull the global `--report <msg>` / `--report=<msg>` / `--report-dry-run`
/// flags out of argv (they work before or after the subcommand name).
pub fn extract_report_args(args: &[String]) -> (Vec<String>, Option<ReportRequest>) {
    let mut rest = Vec::new();
    let mut message: Option<String> = None;
    let mut dry_run = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--report-dry-run" {
            dry_run = true;
            i += 1;
        } else if a == "--report" {
            match args.get(i + 1) {
                Some(v) if !v.starts_with("--") => {
                    message = Some(v.clone());
                    i += 2;
                }
                _ => {
                    message = Some(String::new());
                    i += 1;
                }
            }
        } else if let Some(v) = a.strip_prefix("--report=") {
            message = Some(v.to_string());
            i += 1;
        } else {
            rest.push(a.clone());
            i += 1;
        }
    }
    let req = message
        .or_else(|| dry_run.then(String::new))
        .map(|m| ReportRequest {
            message: if m.is_empty() {
                "hdlsim command failed".to_string()
            } else {
                m
            },
            dry_run,
        });
    (rest, req)
}

/// Collect the positional file arguments and -L/--config/-I flags of the
/// failed command, so the reproducer bundle contains the same project view.
fn common_opts_from_args(args: &[String]) -> CommonOpts {
    let mut opts = CommonOpts::default();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "-L" || a == "--lib" {
            if let Some(v) = args.get(i + 1) {
                if let Some((n, p)) = v.split_once('=') {
                    opts.libs.push((n.to_string(), PathBuf::from(p)));
                }
                i += 2;
                continue;
            }
        } else if let Some(v) = a.strip_prefix("--lib=") {
            if let Some((n, p)) = v.split_once('=') {
                opts.libs.push((n.to_string(), PathBuf::from(p)));
            }
        } else if a == "--config" {
            if let Some(v) = args.get(i + 1) {
                opts.config = Some(PathBuf::from(v));
                i += 2;
                continue;
            }
        } else if let Some(v) = a.strip_prefix("--config=") {
            opts.config = Some(PathBuf::from(v));
        } else if a == "-I" || a == "--incdir" {
            if let Some(v) = args.get(i + 1) {
                opts.incdirs.push(PathBuf::from(v));
                i += 2;
                continue;
            }
        } else if let Some(v) = a.strip_prefix("--incdir=") {
            opts.incdirs.push(PathBuf::from(v));
        }
        i += 1;
    }
    opts
}

/// Positional args of the failed command that are existing files.
fn file_args(args: &[String]) -> Vec<PathBuf> {
    if args.is_empty() {
        return Vec::new();
    }
    args[1..]
        .iter()
        .filter(|a| !a.starts_with('-') && std::path::Path::new(a).is_file())
        .map(PathBuf::from)
        .collect()
}

/// File the issue (or dry-run it). Called from `main` when a command exited
/// non-zero and `--report` was given; `exit_code` is the command's exit code.
/// Never touches any token itself — the `gh` CLI does the authenticated API
/// call.
pub fn maybe_file_issue(req: &ReportRequest, original_args: &[String], exit_code: i32) {
    let repo = std::env::var("HDLSIM_ISSUE_REPO").unwrap_or_else(|_| DEFAULT_REPO.to_string());
    let run = |msg: String| eprintln!("hdlsim report: {}", msg);

    // Build the reproducer bundle from the same project view as the command.
    let output = hdl_syntax::diagnostic::take_capture();
    let Some((tar, bundle_path)) = build_repro_bundle(req, original_args, &output, &repo, &run)
    else {
        return;
    };
    // The bundle always goes to a gist (linked from the issue body); on
    // dry-run or gist failure it is saved locally instead.
    let gist = gist_or_none(req, &tar, &run);
    let (title, body, bref) = compose_issue(
        &req.message,
        original_args,
        &output,
        exit_code,
        tar.len(),
        &repo,
        gist.as_deref(),
    );
    let local_bundle = if gist.is_some() {
        None
    } else {
        save_bundle_locally(&bundle_path, tar.len(), &run)
    };
    let body_path = std::env::temp_dir().join(format!("hdlsim-issue-{}.md", std::process::id()));
    if std::fs::write(&body_path, &body).is_err() {
        run("could not write the issue body to a temp file".to_string());
        return;
    }

    file_or_dry_run(
        &repo,
        &title,
        &body_path,
        &bundle_path,
        tar.len(),
        &bref,
        local_bundle.as_deref(),
        req.dry_run,
        &run,
    );
}

/// File the drafted issue, or dry-run it: print what would be filed without
/// touching `gh`, or hand the staged body to `gh issue create`.
// Pass-through of the draft fields to the dry-run report / create step.
#[allow(clippy::too_many_arguments)]
fn file_or_dry_run(
    repo: &str,
    title: &str,
    body_path: &std::path::Path,
    bundle_path: &std::path::Path,
    tar_len: usize,
    bref: &BundleRef,
    local_bundle: Option<&std::path::Path>,
    dry_run: bool,
    run: &dyn Fn(String),
) {
    if dry_run {
        dry_run_report(repo, title, body_path, bundle_path, tar_len, bref, run);
        return;
    }
    create_issue(repo, title, body_path, bref, local_bundle, bundle_path, run);
}

/// Build the reproducer tar from the failed command's project view and stage
/// it as a temp file; returns `(tar bytes, staged bundle path)`, or `None`
/// after reporting why the bundle could not be produced.
fn build_repro_bundle(
    req: &ReportRequest,
    original_args: &[String],
    output: &str,
    repo: &str,
    run: &dyn Fn(String),
) -> Option<(Vec<u8>, PathBuf)> {
    let mut opts = common_opts_from_args(original_args);
    if opts.config.is_none() && opts.libs.is_empty() {
        // Mirror the out-of-the-box behavior: index the cwd as `work`.
        opts.libs.push(("work".to_string(), PathBuf::from(".")));
    }
    let files = file_args(original_args);
    let mut entries = match build_bundle_entries(
        &opts,
        None,
        &req.message,
        &files,
        "hdlsim-repro.tar",
    ) {
        Ok(e) => e,
        Err(e) => {
            run(format!(
                "could not build the reproducer bundle ({e}); file manually at https://github.com/{repo}/issues/new"
            ));
            return None;
        }
    };
    if !output.is_empty() {
        // Keep the full (untruncated) output inside the bundle.
        let capped = if output.len() > 1_000_000 {
            output[..floor_char_boundary(output, 1_000_000)].to_string()
        } else {
            output.to_string()
        };
        entries.push(BundleEntry {
            path: "OUTPUT.txt".to_string(),
            data: capped.into_bytes(),
        });
    }
    let tar = match write_tar(&entries) {
        Ok(t) => t,
        Err(e) => {
            run(format!("could not pack the bundle ({e})"));
            return None;
        }
    };
    let bundle_path = std::env::temp_dir().join(format!("hdlsim-repro-{}.tar", std::process::id()));
    if std::fs::write(&bundle_path, &tar).is_err() {
        run("could not write the bundle to a temp file".to_string());
        return None;
    }
    Some((tar, bundle_path))
}

/// Upload the bundle as a gist unless this is a dry run; on success announce
/// the upload, on failure report and return `None` (the caller then saves the
/// bundle locally).
fn gist_or_none(req: &ReportRequest, tar: &[u8], run: &dyn Fn(String)) -> Option<String> {
    if req.dry_run {
        return None;
    }
    match upload_gist(tar, &req.message) {
        Ok(url) => {
            run(format!(
                "reproducer bundle ({} bytes) uploaded to gist {url}",
                tar.len()
            ));
            Some(url)
        }
        Err(e) => {
            run(format!(
                "could not upload the reproducer bundle as a gist ({e}); \
                 falling back to a local bundle — attach it to the issue manually"
            ));
            None
        }
    }
}

/// Copy the staged bundle to `./hdlsim-repro.tar` as the attachment fallback
/// and report where it landed; `None` if the copy failed.
fn save_bundle_locally(
    bundle_path: &std::path::Path,
    tar_len: usize,
    run: &dyn Fn(String),
) -> Option<PathBuf> {
    let local = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("hdlsim-repro.tar");
    let copied = std::fs::copy(bundle_path, &local)
        .ok()
        .map(|_| local.clone());
    if let Some(l) = &copied {
        run(format!(
            "could not upload a gist \u{2014} bundle ({} bytes) saved to {}",
            tar_len,
            l.display()
        ));
    }
    copied
}

/// Print what would be filed without touching `gh`.
fn dry_run_report(
    repo: &str,
    title: &str,
    body_path: &std::path::Path,
    bundle_path: &std::path::Path,
    tar_len: usize,
    bref: &BundleRef,
    run: &dyn Fn(String),
) {
    run(format!(
        "dry run — no issue or gist was created.\n\
         title: {title}\n\
         issue body: {}\n\
         reproducer bundle: {} ({} bytes, {})\n\
         would run: gh issue create --repo {repo} --title <title> --body-file {}",
        body_path.display(),
        bundle_path.display(),
        tar_len,
        match bref {
            BundleRef::Gist(_) => "would be uploaded as a gist and linked",
            BundleRef::Local => {
                "would be uploaded as a gist and linked (dry-run does not upload; fallback ./hdlsim-repro.tar)"
            }
        },
        body_path.display(),
    ));
}

/// File the issue via `gh issue create` and report the outcome (created,
/// gh failure, or gh missing). Never touches any token itself.
fn create_issue(
    repo: &str,
    title: &str,
    body_path: &std::path::Path,
    bref: &BundleRef,
    local_bundle: Option<&std::path::Path>,
    bundle_path: &std::path::Path,
    run: &dyn Fn(String),
) {
    run(format!(
        "filing a PUBLIC issue at github.com/{repo} — the attached bundle contains your source files"
    ));
    let Some(gh) = which("gh") else {
        run(format!(
            "the `gh` CLI was not found on PATH — install/auth it (`gh auth login`, or set GITHUB_TOKEN), \
             or file manually: https://github.com/{repo}/issues/new (attach {bundle})",
            bundle = bundle_path.display()
        ));
        return;
    };
    run_gh_issue_create(
        &gh,
        repo,
        title,
        body_path,
        bref,
        local_bundle,
        bundle_path,
        run,
    );
}

/// Run `gh issue create` with the drafted body and report the outcome:
/// created (with the URL), gh failure (with the manual-file fallback), or
/// spawn error.
// All eight params are used verbatim in the gh invocation / failure hints.
#[allow(clippy::too_many_arguments)]
fn run_gh_issue_create(
    gh: &std::path::Path,
    repo: &str,
    title: &str,
    body_path: &std::path::Path,
    bref: &BundleRef,
    local_bundle: Option<&std::path::Path>,
    bundle_path: &std::path::Path,
    run: &dyn Fn(String),
) {
    let out = Command::new(gh)
        .args([
            "issue",
            "create",
            "--repo",
            repo,
            "--title",
            title,
            "--body-file",
            &body_path.to_string_lossy(),
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let url = String::from_utf8_lossy(&o.stdout).trim().to_string();
            run(format!(
                "issue created: {url} (bundle: {bundle})",
                bundle = bundle_path.display()
            ));
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let attach = attach_hint(bref, local_bundle, bundle_path);
            run(format!(
                "`gh issue create` failed: {err}\n\
                 file manually: https://github.com/{repo}/issues/new — {attach} \
                 (issue body saved at {body})",
                body = body_path.display()
            ));
        }
        Err(e) => {
            run(format!(
                "could not run `gh` ({e}); file manually: https://github.com/{repo}/issues/new \
                 (bundle: {bundle}, body: {body})",
                bundle = bundle_path.display(),
                body = body_path.display()
            ));
        }
    }
}

/// Where the bundle lives when `gh issue create` failed: the gist link from
/// the body draft, or the local/staged bundle path to attach manually.
fn attach_hint(
    bref: &BundleRef,
    local_bundle: Option<&std::path::Path>,
    bundle_path: &std::path::Path,
) -> String {
    match bref {
        BundleRef::Gist(url) => format!("the bundle is at {url} (linked in the body draft)"),
        _ => match local_bundle {
            Some(l) => format!("attach the bundle at {}", l.display()),
            None => format!("attach the bundle at {}", bundle_path.display()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_report_forms() {
        let (rest, req) = extract_report_args(&[
            "check".to_string(),
            "top.vhd".to_string(),
            "--report".to_string(),
            "it broke".to_string(),
        ]);
        assert_eq!(rest, vec!["check", "top.vhd"]);
        let req = req.unwrap();
        assert_eq!(req.message, "it broke");
        assert!(!req.dry_run);

        let (rest, req) = extract_report_args(&[
            "--report=msg".to_string(),
            "run".to_string(),
            "--report-dry-run".to_string(),
        ]);
        assert_eq!(rest, vec!["run"]);
        let req = req.unwrap();
        assert_eq!(req.message, "msg");
        assert!(req.dry_run);

        let (_, req) = extract_report_args(&["check".to_string()]);
        assert!(req.is_none());

        // `--report-dry-run` alone previews with the default message.
        let (rest, req) = extract_report_args(&[
            "check".to_string(),
            "top.vhd".to_string(),
            "--report-dry-run".to_string(),
        ]);
        assert_eq!(rest, vec!["check", "top.vhd"]);
        let req = req.unwrap();
        assert_eq!(req.message, "hdlsim command failed");
        assert!(req.dry_run);
    }
}
