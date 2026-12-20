//! Elaboration error type: a message plus an optional instance-path context
//! chain, attached while unwinding the instantiation tree.

/// Elaboration errors. `UnknownUnit` is retryable: a `UnitResolver` may load
/// the missing unit and elaboration restarts.
#[derive(Debug, thiserror::Error)]
pub enum ElabError {
    /// A design unit referenced by an instantiation is not compiled yet.
    #[error("{where_}: unknown design unit '{name}'{required_at}")]
    UnknownUnit {
        name: String,
        where_: String,
        /// The ` (required at file:line:col)` clause naming the
        /// instantiation statement that needs the unit; empty when no
        /// location was recorded (top-level resolution).
        required_at: String,
    },
    /// Any other elaboration failure.
    #[error("{0}")]
    Message(String),
    /// A failure with the instance path it occurred under, added while
    /// unwinding the instantiation tree in `instantiate_children`.
    #[error("{context}: {inner}")]
    Context {
        context: String,
        #[source]
        inner: Box<ElabError>,
    },
}

/// The ` (required at file:line:col)` clause an unknown-unit error carries:
/// the instantiation statement that needs the missing unit. Empty when the
/// lowerer recorded no location (synthesized instances).
pub(crate) fn required_at_suffix(at: Option<&str>) -> String {
    at.map(|loc| format!(" (required at {loc})"))
        .unwrap_or_default()
}

/// Append the required-at clause to a resolver's not-found message: the
/// resolver knows what it searched, the error knows where the unit is
/// needed — the final message carries both.
pub(crate) fn with_required_at(msg: &str, required_at: &str) -> String {
    if required_at.is_empty() {
        msg.to_string()
    } else {
        format!("{msg}{required_at}")
    }
}

impl ElabError {
    /// Attach the instance path this error occurred under. `UnknownUnit`
    /// passes through unchanged: the on-demand-resolution retry loop in
    /// `elaborate_with_opts` matches on that variant.
    pub fn in_context(self, context: String) -> ElabError {
        match self {
            ElabError::UnknownUnit { .. } => self,
            other => ElabError::Context {
                context,
                inner: Box::new(other),
            },
        }
    }

    /// The retry loop's final failure: the resolver had its chance and the
    /// unit is genuinely absent. The requirement site (if recorded) is kept
    /// in the message.
    pub(crate) fn top_unknown_unit(name: String, required_at: String) -> ElabError {
        ElabError::UnknownUnit {
            name,
            where_: "top".to_string(),
            required_at,
        }
    }
}
