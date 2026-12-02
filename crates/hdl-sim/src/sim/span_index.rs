//! Kernel-side `file:line` rendering for watch lines. The kernel holds no
//! `SourceDb`, so the CLI snapshots the file table (name + line-start
//! offsets per `FileId`) once at configure time and watch prints render
//! statement spans without a lifetime-bound db reference.
//!
//! Child module of `sim` so it can hang off `Simulator`, the same pattern
//! as `sim/observe.rs`.

use super::Simulator;
use hdl_syntax::source::{SourceDb, Span};

/// File name + line-start offsets per `FileId` (dense from 0, the
/// registration order in the [`SourceDb`]).
pub(super) struct SpanIndex {
    files: Vec<(String, Vec<u32>)>,
}

impl SpanIndex {
    /// Snapshot the db's file table: per file, the byte offset just after
    /// each `\n` (the start of lines 2..n; line 1 starts at 0).
    pub(super) fn build(db: &SourceDb) -> SpanIndex {
        let files = db
            .files()
            .map(|(_, f)| {
                let starts: Vec<u32> = f
                    .text()
                    .bytes()
                    .enumerate()
                    .filter(|(_, b)| *b == b'\n')
                    .map(|(i, _)| i as u32 + 1)
                    .collect();
                (f.name().to_string(), starts)
            })
            .collect();
        SpanIndex { files }
    }

    /// `file:line` for a span, counting newlines before the span's end —
    /// the same convention as the CLI's `span_loc` (a statement's last
    /// line, not where a multi-line statement begins). Unresolvable ids
    /// render as `file<N>` rather than failing: watch lines are diagnostics.
    pub(super) fn locate(&self, span: Span) -> String {
        let Some((name, starts)) = self.files.get(span.file.0 as usize) else {
            return format!("file{}", span.file.0);
        };
        let nl_before = starts.partition_point(|&s| s < span.end.saturating_sub(1));
        format!("{name}:{}", nl_before + 1)
    }
}

impl Simulator {
    /// Install the span snapshot the watch printer renders statement spans
    /// with. Called from the CLI after elaboration (the db is alive there);
    /// without it, process-watch statement lines degrade to raw file ids.
    pub fn install_span_index(&mut self, db: &SourceDb) {
        self.span_index = Some(SpanIndex::build(db));
    }
}
