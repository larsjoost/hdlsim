//! Fallback-reason classification: Class A (capability gap) vs Class B (X-guard).
//!
//! Class A reasons are constructs that could be compiled to two-state Rust
//! but are not yet (missing codegen arms, conservative proofs, width caps).
//! They are hdlsim bugs, fixable by extending the AOT subset.
//!
//! Class B reasons are X-divergence guards: the four-state interpreter
//! produces X/Z where the two-state AOT would produce 0/1, so falling back
//! is correct. They can only be lifted by making the AOT four-state
//! (docs/aot-completion-plan.md Goal B / Phase 5).
//!
//! The classification is best-effort over the reject-reason strings emitted
//! across the `aot/` modules. When a reason is ambiguous, it is classified
//! Class A (capability gap) — those are the ones `--aot-strict` should flag
//! and the ones Phase 2–3 work through. Class B is reserved for reasons
//! whose comments explicitly cite X-divergence.

/// Which class a fallback reason belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RejectClass {
    /// Capability gap: could be compiled to two-state Rust, not yet implemented.
    Capability,
    /// X-divergence guard: interpreter yields X/Z, two-state AOT cannot represent it.
    XGuard,
}

impl RejectClass {
    /// Short label for log lines and census records.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Capability => "capability",
            Self::XGuard => "x-guard",
        }
    }
}

/// Classify a fallback reject reason. When a `cause` is supplied (the
/// deepest reject site recorded by `funcall::reject`), it is checked first —
/// the top-level reason can be a generic wrapper ("unsupported expr:
/// function '...'") while the cause names the actual X-divergence ("read of
/// never-written slot"). Reasons not matching any X-guard pattern default
/// to `Capability` (the fixable class).
pub(super) fn classify_reason(reason: &str, cause: Option<&str>) -> RejectClass {
    if let Some(c) = cause {
        if is_x_guard(c) {
            return RejectClass::XGuard;
        }
    }
    if is_x_guard(reason) {
        return RejectClass::XGuard;
    }
    RejectClass::Capability
}

/// True when the reason/cause string cites an X-divergence guard: the
/// four-state interpreter produces X/Z where the two-state AOT cannot
/// represent it. Uses substring matching so "process N: " prefixes,
/// "function_name: " cause prefixes, and " (at file:line:col)" suffixes
/// are all ignored.
fn is_x_guard(text: &str) -> bool {
    [
        "mixed-width bitwise operand extension",
        "zero replicate count",
        "memory file task unknown data",
        "matching equality runtime choice",
        "matching relational runtime choice",
        "matching equality metavalue",
        "matching relational metavalue",
        "wide matching equality",
        "wide matching relational",
        "delayed assignment on multi-driven signal",
        "edge expression on partially written signal",
        "read of never-written slot",
        "signed shift amount extension",
        "syscall 'readmemh'",
        "syscall 'readmemb'",
    ]
    .iter()
    .any(|pat| text.contains(pat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_reasons_classify_as_capability() {
        for reason in [
            "process 0: inexact constant pow (at foo.v:4:18)",
            "process 0: unsupported tostring expr (at foo.v:5:12)",
            "process 0: display float argument (at foo.v:6:12)",
            "process 0: procedural continuous assignment RHS (at foo.v:7:11)",
            "process 0: matching case (case?) (at foo.v:8:11)",
            "process 0: unsupported expr: function 'foo' (at foo.v:9:11)",
            "process 0: expression width 130 (>128) (at foo.v:10:11)",
            "process 0: dynamic report message (at foo.v:11:11)",
            "process 0: wide arithmetic shift (at foo.v:13:11)",
        ] {
            assert_eq!(
                classify_reason(reason, None),
                RejectClass::Capability,
                "{reason}"
            );
        }
    }

    #[test]
    fn x_guard_reasons_classify_as_x_guard() {
        for reason in [
            "process 0: mixed-width bitwise operand extension (at foo.v:4:18)",
            "process 0: zero replicate count (at foo.v:5:12)",
            "process 0: memory file task unknown data (at foo.v:6:12)",
            "process 0: matching equality runtime choice (at foo.v:7:12)",
            "process 0: matching relational metavalue choice (at foo.v:8:12)",
            "process 0: delayed assignment on multi-driven signal 's' (at foo.v:9:12)",
            "process 0: edge expression on partially written signal (at foo.v:10:12)",
            "process 0: signed shift amount extension (at foo.v:12:11)",
            "process 0: syscall 'readmemh' (at foo.v:11:12)",
        ] {
            assert_eq!(
                classify_reason(reason, None),
                RejectClass::XGuard,
                "{reason}"
            );
        }
    }

    #[test]
    fn cause_checked_first() {
        // Top-level reason is a generic wrapper; the cause names the X-guard.
        let reason = "process 0: unsupported expr: function 'uninit_sel' (at foo.v:14:18)";
        let cause = "uninit_sel: read of never-written slot 1 (at foo.v:7:14)";
        assert_eq!(classify_reason(reason, Some(cause)), RejectClass::XGuard);
        // Without the cause, the generic wrapper defaults to Capability.
        assert_eq!(classify_reason(reason, None), RejectClass::Capability);
    }

    #[test]
    fn cause_capability_keeps_capability() {
        let reason = "process 0: unsupported expr: function 'scaled' (at foo.v:14:5)";
        let cause = "scaled: unsupported signature";
        assert_eq!(
            classify_reason(reason, Some(cause)),
            RejectClass::Capability
        );
    }
}
