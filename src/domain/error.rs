// src/domain/error.rs — the single domain error type.
//
// All other domain functions return `Result<_, DomainError>`. Pure: no
// `std::process`, no `std::env`, no I/O.

/// The single domain error type.
///
/// All variants are deliberately small — paths are summarised, never
/// included verbatim. The full PATH is logged via blake3 hash in
/// `commands/run.rs`.
#[derive(Debug, thiserror::Error)]
pub enum DomainError {
    /// A path entry failed validation (e.g. the extra-paths parser
    /// encountered a malformed line, or the home-relative candidate did
    /// not canonicalise).
    #[error("invalid path entry `{entry}`: {reason}")]
    InvalidPathEntry {
        /// The offending entry, as it appeared in the input.
        entry: String,
        /// Short, human-readable reason (`"must be a directory"`, `"empty"`,
        /// `"starts with ~ but no path component"`, etc).
        reason: &'static str,
    },

    /// The final PATH string failed the `/usr/bin` sanity check. This is
    /// treated as a hard failure for the run command — it falls all the
    /// way through to the `SafeFallback` tier before publishing. Kept as
    /// an error so the audit log can record that the sanity check fired
    /// (constructed in `commands/run.rs`'s defense-in-depth check).
    #[error("sanity check failed: PATH summary `{path_summary}` did not contain `/usr/bin`")]
    SanityCheckFailed {
        /// A short summary of the path (truncated to ~40 chars), never the
        /// full string. Privacy: the full path is logged separately via
        /// blake3 hash in `commands/run.rs`.
        path_summary: String,
    },

    /// Two sources contributed the same entry with conflicting provenance.
    /// Unwinnable — the merge logic returns `Err`. Surfaced only in
    /// tests; production callers don't construct this.
    #[error("merge conflict on `{duplicate}` between {sources:?}")]
    MergeConflict {
        /// The duplicate entry, canonicalised.
        duplicate: String,
        /// The two sources that disagreed.
        sources: (String, String),
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages_are_informative() {
        let e = DomainError::InvalidPathEntry {
            entry: "/bad".into(),
            reason: "must be a directory",
        };
        let s = e.to_string();
        assert!(s.contains("/bad"), "Display must include the entry: {s}");
        assert!(
            s.contains("must be a directory"),
            "Display must include the reason: {s}"
        );
        assert!(s.len() < 200, "Display too long: {s}");
    }

    #[test]
    fn errors_are_send_sync_static() {
        // Tracing events cross thread boundaries; the type must satisfy
        // these bounds. A `const`-asserted generic function checks at
        // compile time without triggering the used-underscore-items lint.
        const fn assert_send_sync_static<T: Send + Sync + 'static>() {}
        assert_send_sync_static::<DomainError>();
    }
}
