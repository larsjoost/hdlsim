//! Elaboration error type: a message plus an optional instance-path context
//! chain, attached while unwinding the instantiation tree.

/// Elaboration errors. `UnknownUnit` is retryable: a `UnitResolver` may load
/// the missing unit and elaboration restarts.
#[derive(Debug, thiserror::Error)]
pub enum ElabError {
    /// A design unit referenced by an instantiation is not compiled yet.
    #[error("{where_}: unknown design unit '{name}'")]
    UnknownUnit { name: String, where_: String },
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
}
