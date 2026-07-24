// src/domain/error.rs — the single domain error type.
//
// All other domain functions return `Result<_, DomainError>`. Pure: no
// `std::process`, no `std::env`, no I/O. Maps to four `ErrorCategory` values
// that the CLI uses to pick exit codes (see `commands/run.rs` etc).

use std::fmt;

/// Coarse classification for CLI exit-code handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCategory {
    /// Invalid input shape or content from the user / env. CLI exits 2.
    Configuration,
    /// Runtime degradation that the run command can absorb (publish a
    /// fallback PATH). CLI logs and exits 0. The whole point of
    /// dev-path-agent is fail-safety.
    Runtime,
    /// Internal invariant broken. CLI exits 1.
    Invariant,
    /// An external system (launchd, plist, shell) returned an error. CLI
    /// logs and exits 0 when the run command can absorb it; the installer
    /// propagates the error to the caller.
    External,
}

impl fmt::Display for ErrorCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Configuration => "configuration",
            Self::Runtime => "runtime",
            Self::Invariant => "invariant",
            Self::External => "external",
        })
    }
}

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

    /// A runtime degradation happened: a tier fell back. Logged at WARN.
    /// The run command absorbs this and still publishes something sane.
    #[error("tier degradation {from} -> {to}: {reason}")]
    TierDegradation {
        /// The tier that was supposed to be published.
        from: &'static str,
        /// The tier that was published instead.
        to: &'static str,
        /// Why the fall-back happened.
        reason: String,
    },

    /// The final PATH string failed the `/usr/bin` sanity check. This is
    /// treated as a hard failure for the run command — it falls all the
    /// way through to the `SafeFallback` tier before publishing. Kept as
    /// an error so the audit log can record that the sanity check fired.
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

impl DomainError {
    /// Map this error to a coarse `ErrorCategory` for CLI exit-code handling.
    ///
    /// The CLI in `commands/run.rs` uses this to decide:
    /// - `Configuration` → exit 2 (caller gave us something we can't parse)
    /// - `Runtime` → log at WARN, exit 0 (degraded but still published)
    /// - `Invariant` → exit 1 (we have a bug)
    /// - `External` → log at WARN, exit 0 (a system dependency failed; the
    ///   run command may still publish the safe fallback)
    #[must_use]
    pub const fn category(&self) -> ErrorCategory {
        match self {
            Self::InvalidPathEntry { .. } => ErrorCategory::Configuration,
            Self::TierDegradation { .. } | Self::SanityCheckFailed { .. } => ErrorCategory::Runtime,
            Self::MergeConflict { .. } => ErrorCategory::Invariant,
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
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
    fn category_mapping_is_stable() {
        let cases = [
            (
                DomainError::InvalidPathEntry {
                    entry: "x".into(),
                    reason: "y",
                },
                ErrorCategory::Configuration,
            ),
            (
                DomainError::TierDegradation {
                    from: "LoginPlusCurated",
                    to: "CuratedOnly",
                    reason: "shell capture returned None".into(),
                },
                ErrorCategory::Runtime,
            ),
            (
                DomainError::SanityCheckFailed {
                    path_summary: "/a:/b".into(),
                },
                ErrorCategory::Runtime,
            ),
            (
                DomainError::MergeConflict {
                    duplicate: "/a".into(),
                    sources: ("login".into(), "curated".into()),
                },
                ErrorCategory::Invariant,
            ),
        ];
        for (err, expected) in cases {
            assert_eq!(err.category(), expected, "wrong category for {err}");
        }
    }

    #[test]
    fn category_display_is_lowercase() {
        // The lowercase strings are part of the contract — the tracing
        // event uses them as the `category` field.
        assert_eq!(ErrorCategory::Configuration.to_string(), "configuration");
        assert_eq!(ErrorCategory::Runtime.to_string(), "runtime");
        assert_eq!(ErrorCategory::Invariant.to_string(), "invariant");
        assert_eq!(ErrorCategory::External.to_string(), "external");
    }

    #[test]
    fn errors_are_send_sync_static() {
        // Tracing events cross thread boundaries; the type must satisfy
        // these bounds. A `const`-asserted generic function checks at
        // compile time without triggering the used-underscore-items lint.
        const fn assert_send_sync_static<T: Send + Sync + 'static>() {}
        assert_send_sync_static::<DomainError>();
        assert_send_sync_static::<ErrorCategory>();
    }
}
