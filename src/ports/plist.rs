// src/ports/plist.rs — the `Plist` port trait.
//
// The plist boundary: the only place that parses plist bytes or shells
// out to `plutil -lint`. Production code uses the trait via
// `&dyn Plist`; tests use the `MockPlist` recording adapter.

/// Parsed plist document.
///
/// `SystemPlist::parse` (the production adapter) parses via
/// `plist::Value::from_reader` to confirm the bytes are valid plist XML,
/// then discards that intermediate value — callers only ever care whether
/// parsing succeeded (`?`), never the parsed structure. This marker type
/// carries the original bytes through instead, which keeps the trait
/// object-safe and lets tests assert on the input verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlistDoc {
    /// The bytes that were parsed.
    pub bytes: Vec<u8>,
}

/// Errors that any `Plist` implementation can return.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PlistError {
    /// The plist bytes are not valid plist XML or binary plist.
    #[error("failed to parse plist: {0}")]
    Parse(String),

    /// `plutil -lint` reported errors. The lint output is included.
    #[error("plutil lint failed: {stderr}")]
    Lint {
        /// The exit code from `plutil -lint`, if any.
        code: Option<i32>,
        /// Captured stdout/stderr from `plutil -lint`.
        stderr: String,
    },

    /// `plutil` was not found on `PATH`. The `install` and `uninstall`
    /// commands surface this as a hard error; the `run` command treats
    /// it as `PlistError::LintMissing` and uses its own validator
    /// instead.
    #[error("plutil not found on PATH")]
    LintMissing,
}

/// The plist boundary trait.
pub trait Plist: Send + Sync {
    /// Parse a plist byte slice.
    ///
    /// # Errors
    ///
    /// Returns `PlistError::Parse` on malformed input.
    fn parse(&self, bytes: &[u8]) -> Result<PlistDoc, PlistError>;

    /// Validate that the rendered plist will be accepted by launchd.
    ///
    /// The default implementation calls `plutil -lint` on the bytes. The
    /// mock returns the scripted result.
    ///
    /// # Errors
    ///
    /// - `PlistError::Parse` if the bytes are not parseable.
    /// - `PlistError::Lint` if `plutil -lint` reports errors.
    /// - `PlistError::LintMissing` if `plutil` is not on `PATH`.
    fn validate_renders(&self, bytes: &[u8]) -> Result<(), PlistError>;
}

// ─── Recording mock (test-support) ───────────────────────────────────────────

/// Scripted return value for `MockPlist::parse`.
#[cfg(any(test, feature = "test"))]
#[derive(Debug, Clone, Default)]
pub struct PlistParseResponse {
    /// `PlistDoc` to return on success.
    pub doc: Option<PlistDoc>,
    /// Error to return instead.
    pub error: Option<PlistError>,
}

/// Scripted return value for `MockPlist::validate_renders`.
#[cfg(any(test, feature = "test"))]
#[derive(Debug, Clone, Default)]
pub struct PlistValidateResponse {
    /// Error to return; `None` means success.
    pub error: Option<PlistError>,
}

#[cfg(any(test, feature = "test"))]
#[derive(Debug, Default)]
pub struct MockPlist {
    /// Recorded bytes passed to `parse`.
    pub parsed_bytes: std::sync::Mutex<Vec<Vec<u8>>>,
    /// Recorded bytes passed to `validate_renders`.
    pub validated_bytes: std::sync::Mutex<Vec<Vec<u8>>>,
    /// Scripted response for `parse`.
    pub parse_response: std::sync::Mutex<PlistParseResponse>,
    /// Scripted response for `validate_renders`.
    pub validate_response: std::sync::Mutex<PlistValidateResponse>,
}

#[cfg(any(test, feature = "test"))]
impl MockPlist {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            parsed_bytes: std::sync::Mutex::new(Vec::new()),
            validated_bytes: std::sync::Mutex::new(Vec::new()),
            parse_response: std::sync::Mutex::new(PlistParseResponse {
                doc: None,
                error: None,
            }),
            validate_response: std::sync::Mutex::new(PlistValidateResponse { error: None }),
        }
    }
}

#[cfg(any(test, feature = "test"))]
#[expect(
    clippy::expect_used,
    reason = "test-only mock: Mutex poisoning indicates a test bug, not a runtime condition"
)]
impl Plist for MockPlist {
    fn parse(&self, bytes: &[u8]) -> Result<PlistDoc, PlistError> {
        self.parsed_bytes
            .lock()
            .expect("MockPlist::parsed_bytes lock poisoned")
            .push(bytes.to_vec());
        let resp = self
            .parse_response
            .lock()
            .expect("MockPlist::parse_response lock poisoned")
            .clone();
        if let Some(err) = resp.error {
            return Err(err);
        }
        if let Some(doc) = resp.doc {
            return Ok(doc);
        }
        // Default: return a marker doc carrying the input bytes.
        Ok(PlistDoc {
            bytes: bytes.to_vec(),
        })
    }

    fn validate_renders(&self, bytes: &[u8]) -> Result<(), PlistError> {
        self.validated_bytes
            .lock()
            .expect("MockPlist::validated_bytes lock poisoned")
            .push(bytes.to_vec());
        let err = self
            .validate_response
            .lock()
            .expect("MockPlist::validate_response lock poisoned")
            .error
            .clone();
        if let Some(err) = err {
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;

    #[test]
    fn mock_parse_records_input_and_returns_doc() {
        let m = MockPlist::new();
        let doc = m.parse(b"<plist/>").expect("parse");
        assert_eq!(doc.bytes, b"<plist/>");
        assert_eq!(
            m.parsed_bytes.lock().expect("lock").clone(),
            vec![b"<plist/>".to_vec()]
        );
    }

    #[test]
    fn mock_parse_returns_scripted_error() {
        let m = MockPlist::new();
        *m.parse_response.lock().expect("lock") = PlistParseResponse {
            doc: None,
            error: Some(PlistError::Parse("bad".into())),
        };
        let err = m.parse(b"x").expect_err("expected error");
        assert!(matches!(err, PlistError::Parse(_)));
    }

    #[test]
    fn mock_validate_returns_scripted_error() {
        let m = MockPlist::new();
        *m.validate_response.lock().expect("lock") = PlistValidateResponse {
            error: Some(PlistError::Lint {
                code: Some(1),
                stderr: "bad".into(),
            }),
        };
        let err = m.validate_renders(b"x").expect_err("expected error");
        assert!(matches!(err, PlistError::Lint { .. }));
    }
}
