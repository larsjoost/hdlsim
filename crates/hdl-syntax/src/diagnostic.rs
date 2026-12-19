//! Diagnostics: errors and warnings as values.
//!
//! Invariant: nothing in the parser or lexer panics on user input — every problem
//! is a [`Diagnostic`]. Codes are stable strings (`E0001`, `W0001`, ...) registered
//! centrally so `--help <code>` can explain them; new checks add codes without
//! touching existing ones.

use crate::source::{SourceDb, Span};
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

mod cache;
mod codes;
mod color;
mod dedup;

use dedup::dedup_key;

pub use cache::{decode_diags, encode_diags};
pub use codes::{explain_code, explained_codes};
pub use color::{color_enabled, color_mode, paint, set_color_mode, ColorMode};

/// SGR code for a severity: error bold red, warning bold yellow, note bold blue.
fn sev_code(sev: Severity) -> &'static str {
    match sev {
        Severity::Error => "1;31",
        Severity::Warning => "1;33",
        Severity::Note => "1;34",
    }
}

/// One-based line/column of a span start plus the rendered line-number gutter
/// width — the shared geometry for the location, snippet, and help lines.
struct LinePos {
    line: u32,
    col: u32,
    w: usize,
}

/// One diagnostic. `span` is `None` for file-level messages.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub span: Option<Span>,
    pub message: String,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Option<Span>, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code,
            severity: Severity::Error,
            span,
            message: message.into(),
            help: None,
        }
    }

    pub fn warning(
        code: &'static str,
        span: Option<Span>,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            code,
            severity: Severity::Warning,
            span,
            message: message.into(),
            help: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Diagnostic {
        self.help = Some(help.into());
        self
    }

    /// rustc-style rendering:
    /// ```text
    /// error[E0001]: missing semicolon
    ///   --> t.vhd:2:4
    ///    |
    ///  2 |   wire x
    ///    |      ^^^
    ///    |
    ///    = help: add `;` here
    /// ```
    /// Render with the global color mode (see [`color_enabled`]).
    pub fn render(&self, db: &SourceDb) -> String {
        self.render_with(db, color_enabled())
    }

    /// Render with explicit color on/off.
    pub fn render_with(&self, db: &SourceDb, color: bool) -> String {
        let mut out = String::new();
        let head = format!("{}[{}]:", self.severity.name(), self.code);
        let _ = write!(
            out,
            "{} {}",
            paint(color, sev_code(self.severity), &head),
            self.message
        );
        if let Some(span) = self.span {
            self.render_span(db, color, span, &mut out);
        }
        out
    }

    /// The `--> file:line:col` location, the quoted source line with its caret
    /// run, and the optional `= help:` note — everything under the header of a
    /// spanned diagnostic.
    fn render_span(&self, db: &SourceDb, color: bool, span: Span, out: &mut String) {
        let file = db.file(span.file);
        let (line, col) = file.line_col(span.start);
        let pos = LinePos {
            line,
            col,
            w: line.to_string().len(), // gutter width = line-number digits
        };
        let loc = format!("--> {}:{}:{}", file.name(), pos.line, pos.col);
        let _ = write!(
            out,
            "\n{}{}",
            " ".repeat(pos.w + 1),
            paint(color, "1", &loc)
        );
        self.render_snippet(db, color, span, &pos, out);
        self.render_help(color, pos.w, out);
    }

    /// The `= help:` note under the snippet, when present.
    fn render_help(&self, color: bool, w: usize, out: &mut String) {
        if let Some(help) = &self.help {
            let _ = write!(
                out,
                "\n{} {}",
                " ".repeat(w + 1),
                paint(color, "1;36", &format!("= help: {}", help))
            );
        }
    }

    /// The source line under a diagnostic — tabs expanded (the caret column
    /// is computed on the expanded text so it stays aligned) — with the gutter
    /// and the caret run clamped to the first line.
    fn render_snippet(
        &self,
        db: &SourceDb,
        color: bool,
        span: Span,
        pos: &LinePos,
        out: &mut String,
    ) {
        let raw = db.line_of(span.file, span.start);
        let text = raw.replace('\t', "    ");
        let disp_col = {
            let mut c = 1usize;
            for ch in raw.chars().take((pos.col - 1) as usize) {
                c += if ch == '\t' { 4 } else { 1 };
            }
            c
        };
        let _ = write!(out, "\n{} |", " ".repeat(pos.w + 1));
        let _ = write!(out, "\n {:>w$} | {}", pos.line, text, w = pos.w);
        // Caret run: span clamped to the first line.
        let line_end = span.start as usize + raw.len();
        let caret_end = (span.end as usize)
            .min(line_end)
            .max(span.start as usize + 1);
        let caret_len = (caret_end - span.start as usize).max(1);
        let _ = write!(
            out,
            "\n{} | {}{}",
            " ".repeat(pos.w + 1),
            " ".repeat(disp_col - 1),
            paint(color, sev_code(self.severity), &"^".repeat(caret_len))
        );
        let _ = write!(out, "\n{} |", " ".repeat(pos.w + 1));
    }

    /// Machine-readable rendering (one JSON object, no trailing newline) for
    /// agents and scripts that consume diagnostics programmatically
    /// (`--error-format json`): every field is stable and typed —
    /// `{"code":"E0301","severity":"error","message":"...","file":"t.v",
    ///    "line":2,"column":4,"byte_start":12,"byte_end":17,"help":null}`.
    /// Location fields are `null` for file-level diagnostics. Color is never
    /// emitted. Rendering never fails: any input string is escaped.
    pub fn render_json(&self, db: &SourceDb) -> String {
        let mut out = String::from("{\"code\":");
        json_str(&mut out, self.code);
        out.push_str(",\"severity\":");
        json_str(&mut out, self.severity.name());
        out.push_str(",\"message\":");
        json_str(&mut out, &self.message);
        match self.span {
            Some(span) => {
                let file = db.file(span.file);
                let (line, col) = file.line_col(span.start);
                out.push_str(",\"file\":");
                json_str(&mut out, file.name());
                let _ = write!(
                    out,
                    ",\"line\":{line},\"column\":{col},\"byte_start\":{},\"byte_end\":{}",
                    span.start, span.end
                );
            }
            None => {
                out.push_str(
                    ",\"file\":null,\"line\":null,\"column\":null,\"byte_start\":null,\"byte_end\":null"
                );
            }
        }
        out.push_str(",\"help\":");
        match &self.help {
            Some(h) => json_str(&mut out, h),
            None => out.push_str("null"),
        }
        out.push('}');
        out
    }
}

/// Append `s` as a quoted, escaped JSON string.
fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// An ordered collection of diagnostics. Iteration is deterministic: insertion
/// order, which parse stages produce in source order.
/// When enabled, every rendered diagnostic block is also appended here —
/// used by `hdlsim --report` to embed the exact command output in the issue.
static CAPTURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Enable or disable diagnostic capture (called by the binary when a
/// `--report` request is active).
pub fn set_capture(on: bool) {
    *CAPTURE.lock().unwrap_or_else(|e| e.into_inner()) =
        if on { Some(String::new()) } else { None };
}

/// Take the captured diagnostic output (empty string when capture is off).
pub fn take_capture() -> String {
    CAPTURE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_default()
}

#[derive(Default, Debug)]
pub struct Diagnostics {
    pub items: Vec<Diagnostic>,
}

impl Diagnostics {
    pub fn new() -> Diagnostics {
        Diagnostics { items: Vec::new() }
    }

    pub fn push(&mut self, d: Diagnostic) {
        self.items.push(d);
    }

    pub fn extend(&mut self, other: impl IntoIterator<Item = Diagnostic>) {
        self.items.extend(other);
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn render_all(&self, db: &SourceDb) -> String {
        self.render_all_with(db, color_enabled())
    }

    /// Render all diagnostics with explicit color on/off.
    pub fn render_all_with(&self, db: &SourceDb, color: bool) -> String {
        let out = self.render_all_plain(db, color);
        if let Some(cap) = CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            cap.push_str(&out);
            cap.push('\n');
        }
        out
    }

    /// Dedup by (code, canonical path, span): the same diagnostic reached
    /// through different library path mappings collapses to one entry.
    /// Returns `(first-occurrence index, total count)` in first-seen order.
    fn dedup_items(&self, db: &SourceDb) -> Vec<(usize, usize)> {
        let mut first: std::collections::HashMap<(String, String, u32, u32), (usize, usize)> =
            std::collections::HashMap::new();
        let mut order: Vec<(String, String, u32, u32)> = Vec::new();
        for (i, d) in self.items.iter().enumerate() {
            let key = dedup_key(d, db);
            match first.get_mut(&key) {
                Some((_, count)) => *count += 1,
                None => {
                    first.insert(key.clone(), (i, 1));
                    order.push(key);
                }
            }
        }
        order.iter().map(|key| first[key]).collect()
    }

    fn render_all_plain(&self, db: &SourceDb, color: bool) -> String {
        let deduped = self.dedup_items(db);
        let mut rendered = Vec::with_capacity(deduped.len());
        let mut errors = 0;
        let mut warnings = 0;
        for (idx, count) in &deduped {
            let d = &self.items[*idx];
            match d.severity {
                Severity::Error => errors += 1,
                Severity::Warning => warnings += 1,
                Severity::Note => {}
            }
            let mut text = d.render_with(db, color);
            if *count > 1 {
                let _ = write!(
                    text,
                    "\n{}",
                    paint(
                        color,
                        "2",
                        &format!(
                            "note: repeated {}× (same location via different path mappings)",
                            count - 1
                        )
                    )
                );
            }
            rendered.push(text);
        }
        let mut out = rendered.join("\n\n");
        out.push_str(&summary_footer(color, errors, warnings));
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    /// Machine-readable rendering of the whole list: one JSON object per
    /// diagnostic ([`Diagnostic::render_json`]), newline-separated — JSON
    /// Lines, so a consumer can parse stderr line by line. No human summary
    /// footer: a consumer counts severities itself. Empty list renders as an
    /// empty string, like [`Diagnostics::render_all_with`].
    pub fn render_all_json(&self, db: &SourceDb) -> String {
        let deduped = self.dedup_items(db);
        let mut lines = Vec::with_capacity(deduped.len());
        for (idx, count) in &deduped {
            let d = &self.items[*idx];
            let mut line = d.render_json(db);
            if *count > 1 {
                line.pop();
                let _ = write!(line, ",\"repeated\":{}}}", count - 1);
            }
            lines.push(line);
        }
        let mut out = lines.join("\n");
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        // Same capture contract as `render_all_with`: the `--report` bundle
        // embeds the exact rendered output, whatever the armed format is.
        if let Some(cap) = CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            cap.push_str(&out);
        }
        out
    }
}

/// rustc-style summary footer: error and warning counts, painted by severity.
fn summary_footer(color: bool, errors: usize, warnings: usize) -> String {
    let mut out = String::new();
    if errors > 0 {
        let _ = write!(
            out,
            "\n{}",
            paint(
                color,
                "1;31",
                &format!(
                    "error: could not compile due to {} previous error{}",
                    errors,
                    if errors == 1 { "" } else { "s" }
                )
            )
        );
    }
    if warnings > 0 {
        let _ = write!(
            out,
            "\n{}",
            paint(
                color,
                "1;33",
                &format!(
                    "warning: {} warning{} generated",
                    warnings,
                    if warnings == 1 { "" } else { "s" }
                )
            )
        );
    }
    out
}

#[cfg(test)]
mod tests;
