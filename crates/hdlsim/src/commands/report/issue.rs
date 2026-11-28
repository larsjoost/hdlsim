//! Issue text composition for the `--report` flow: the issue title/body is
//! assembled from the failure message, the captured command output, and the
//! bundle reference. The bundle itself is never embedded in the body (GitHub
//! rejects bodies over 65536 chars, and base64 inflates the tar); it is
//! linked from an uploaded gist, or saved locally as a fallback.

/// `str::floor_char_boundary` without the MSRV jump (stable since 1.91;
/// the workspace targets 1.85): greatest char boundary ≤ `i`.
pub(crate) fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    while i < s.len() && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Diagnostic codes (`[E0401]`, `[W0401]`, ...) appearing in the captured
/// output, in first-seen order, deduplicated.
fn diagnostic_codes(output: &str) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    let b = output.as_bytes();
    let mut i = 0;
    while i + 7 <= b.len() {
        if b[i] == b'['
            && (b[i + 1] == b'E' || b[i + 1] == b'W')
            && b[i + 2..i + 6].iter().all(|c| c.is_ascii_digit())
            && b[i + 6] == b']'
        {
            let code = output[i + 1..i + 6].to_string();
            if !codes.contains(&code) {
                codes.push(code);
            }
            i += 7;
        } else {
            i += 1;
        }
    }
    codes
}

/// Compose the issue title/body. The bundle itself is never embedded in the
/// body (GitHub rejects bodies over 65536 chars, and base64 inflates the tar);
/// it is linked from an uploaded gist, or saved locally as a fallback.
pub(crate) fn compose_issue(
    message: &str,
    original_args: &[String],
    output: &str,
    exit_code: i32,
    tar_len: usize,
    repo: &str,
    gist: Option<&str>,
) -> (String, String, BundleRef) {
    let title = issue_title(message);
    let shown = cap_output(output);
    let note = bundle_note(gist, tar_len);
    let codes_section = codes_section(output);
    let body = format!(
        "## Problem\n\n{message}\n\n## Command\n\n```\nhdlsim {}\n```\n\n\
         ## Output\n\n```\n{shown}\n```\n\n\
         {codes_section}\
         ## Environment\n\n- hdlsim {}\n- os: {}/{}\n- repo: {repo}\n- exit code: {exit_code}\n\n\
         ## Reproducer bundle\n\n{note}\n\
         ## Reproduce from the bundle\n\n\
         From the bundle above (gist raw link, or the attached/local `hdlsim-repro.tar`):\n\n\
         ```\nhdlsim {} --bundle hdlsim-repro.tar\n```\n",
        original_args.join(" "),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        original_args.join(" "),
    );
    let bref = match gist {
        Some(url) => BundleRef::Gist(url.to_string()),
        None => BundleRef::Local,
    };
    (title, body, bref)
}

/// `[hdlsim] <first line>` — the issue title, first line truncated at 80
/// chars (or the generic title when the message is empty).
fn issue_title(message: &str) -> String {
    let first = message.lines().next().unwrap_or("").trim();
    format!(
        "[hdlsim] {}",
        if first.len() > 80 {
            format!("{}\u{2026}", &first[..80])
        } else if first.is_empty() {
            "command failed".to_string()
        } else {
            first.to_string()
        }
    )
}

/// The command output embedded in the issue body, capped so a huge log
/// cannot blow up the body (the full output lives in the bundle).
fn cap_output(output: &str) -> String {
    const OUTPUT_CAP: usize = 16_000;
    let mut shown = output.trim_end().to_string();
    if shown.len() > OUTPUT_CAP {
        let cut = floor_char_boundary(&shown, OUTPUT_CAP);
        shown = format!(
            "{}\n... [truncated {} bytes; full output in the bundle's OUTPUT.txt]",
            &shown[..cut],
            output.len() - cut
        );
    }
    shown
}

/// The `## Reproducer bundle` paragraph: gist link, or the local-file note.
fn bundle_note(gist: Option<&str>, tar_len: usize) -> String {
    match gist {
        Some(url) => format!(
            "The reproducer bundle ({tar_len} bytes) was uploaded as a gist: {url}\n\
             Raw bundle (base64 tar): `{url}/raw/hdlsim-repro.tar.b64` — decode with \
             `... | base64 -d > repro.tar`, then rerun per REPRO.md inside.\n\
             (The gist is unlisted but linked from this PUBLIC issue, so treat the bundle as\n\
             public; if it contains code you cannot share, edit this issue to remove the link.)\n"
        ),
        None => format!(
            "The reproducer bundle ({tar_len} bytes) was saved as `hdlsim-repro.tar` in the \
             working directory — attach it to this issue.\n"
        ),
    }
}

/// `## Diagnostic codes` section built from the captured output; empty when
/// the output contains no `[E....]`/`[W....]` codes.
fn codes_section(output: &str) -> String {
    let codes = diagnostic_codes(output);
    if codes.is_empty() {
        String::new()
    } else {
        let mut s = String::from(
            "## Diagnostic codes\n\n\
             Scanned from the output above (`hdlsim explain <code>` prints the same text):\n\n",
        );
        for c in &codes {
            match hdl_syntax::diagnostic::explain_code(c) {
                Some(ex) => s.push_str(&format!("- `{c}`: {ex}\n")),
                None => s.push_str(&format!("- `{c}`\n")),
            }
        }
        s.push('\n');
        s
    }
}

/// How the reproducer bundle is referenced from the issue.
pub(crate) enum BundleRef {
    Gist(String),
    Local,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_codes_scans_and_dedupes() {
        assert_eq!(diagnostic_codes(""), Vec::<String>::new());
        let out = "warning[W0401]: a\nerror[E0401]: b\n\u{1b}[1;33mwarning[W0401]:^\u{1b}[0m c\nerror[E0301]: d\nnot a [E12] code\n[x0000]";
        assert_eq!(diagnostic_codes(out), vec!["W0401", "E0401", "E0301"]);
    }

    #[test]
    fn issue_body_contains_message_command_output_and_gist_link() {
        let (title, body, bref) = compose_issue(
            "wrong result",
            &["run".to_string(), "tb.v".to_string()],
            "error[E0401]: unknown identifier 'x'\nwarning[W0401]: degraded",
            1,
            4096,
            "o/r",
            Some("https://gist.github.com/abc123"),
        );
        assert!(title.contains("wrong result"));
        assert!(matches!(bref, BundleRef::Gist(ref u) if u == "https://gist.github.com/abc123"));
        assert!(body.contains("wrong result"));
        assert!(body.contains("hdlsim run tb.v"));
        assert!(body.contains("## Output"));
        assert!(body.contains("unknown identifier 'x'"));
        assert!(body.contains("https://gist.github.com/abc123/raw/hdlsim-repro.tar.b64"));
        assert!(body.contains("4096 bytes"));
        assert!(body.contains("exit code: 1"));
        assert!(body.contains("## Diagnostic codes"));
        assert!(body.contains("`E0401`:"));
        assert!(body.contains("`W0401`:"));
        assert!(body.contains("## Reproduce from the bundle"));
        assert!(body.contains("hdlsim run tb.v --bundle hdlsim-repro.tar"));
    }

    #[test]
    fn issue_body_without_gist_points_at_local_bundle() {
        let (title, body, bref) = compose_issue(
            "big project fails",
            &["check".to_string(), "a.vhd".to_string()],
            "error: boom",
            1,
            60_000,
            "o/r",
            None,
        );
        assert!(matches!(bref, BundleRef::Local));
        assert!(title.contains("big project fails"));
        assert!(body.contains("hdlsim-repro.tar"));
        assert!(body.contains("60000 bytes"));
        assert!(body.contains("hdlsim check a.vhd --bundle hdlsim-repro.tar"));
        assert!(!body.contains("gist.github.com"));
        // No [E....]/[W....] code in the output: no Diagnostic codes section.
        assert!(!body.contains("## Diagnostic codes"));
    }

    #[test]
    fn oversized_output_is_truncated_in_body() {
        let big_out = "x".repeat(100_000);
        let (_, body, _) = compose_issue(
            "m",
            &["check".to_string()],
            &big_out,
            2,
            10,
            "o/r",
            Some("https://gist.github.com/z"),
        );
        assert!(body.contains("truncated"));
        assert!(body.contains("exit code: 2"));
        assert!(body.len() < 30_000);
    }
}
