// src/ports/plist.rs — T08 fills this in.
#![allow(dead_code)]

/// Placeholder Plist trait. T08 replaces.
pub trait Plist: Send + Sync {
    /// Parse a plist byte slice.
    ///
    /// # Errors
    ///
    /// Returns `PlistError::Parse` on malformed input.
    fn parse(&self, bytes: &[u8]) -> Result<PlistDoc, PlistError>;
    /// Validate that the rendered plist will be accepted by launchd.
    ///
    /// # Errors
    ///
    /// Returns `PlistError::Lint` if `plutil -lint` reports errors, or
    /// `PlistError::LintMissing` if `plutil` is not on `PATH`.
    fn validate_renders(&self, bytes: &[u8]) -> Result<(), PlistError>;
}

/// Placeholder parsed document. T08 + T17 will use the real `plist::Value`.
#[derive(Debug, Clone)]
pub struct PlistDoc;

/// Placeholder error. T08 replaces.
#[derive(Debug, thiserror::Error)]
pub enum PlistError {
    #[error("placeholder plist error: {0}")]
    Placeholder(String),
}
