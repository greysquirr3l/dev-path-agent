// src/adapters/system_plist.rs — the real `Plist` implementation.
//
// The only place in the codebase that parses plist bytes or shells out
// to `plutil -lint`. Mirrors the single-call-site discipline established
// by `SystemLaunchctl` for `launchctl`: `grep -rn 'plutil' src/` outside
// this file and `src/ports/plist.rs` (the trait's doc comments) should
// return nothing.

use std::io::{Cursor, Write as _};
use std::process::Command;

use crate::ports::{Plist, PlistDoc, PlistError};

/// Real `Plist` impl backed by the `plist` crate (parsing) and the
/// system `plutil` binary (lint validation).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPlist;

impl SystemPlist {
    /// Construct a new `SystemPlist`. Stateless — no env dependency at
    /// construction, unlike `SystemEnv`/`SystemLaunchctl`.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Plist for SystemPlist {
    fn parse(&self, bytes: &[u8]) -> Result<PlistDoc, PlistError> {
        plist::Value::from_reader(Cursor::new(bytes))
            .map_err(|e| PlistError::Parse(e.to_string()))?;
        Ok(PlistDoc {
            bytes: bytes.to_vec(),
        })
    }

    fn validate_renders(&self, bytes: &[u8]) -> Result<(), PlistError> {
        let mut tmp =
            tempfile::NamedTempFile::new().map_err(|e| PlistError::Parse(e.to_string()))?;
        tmp.write_all(bytes)
            .map_err(|e| PlistError::Parse(e.to_string()))?;
        tmp.flush().map_err(|e| PlistError::Parse(e.to_string()))?;

        let output = match Command::new("plutil").arg("-lint").arg(tmp.path()).output() {
            Ok(output) => output,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(PlistError::LintMissing);
            }
            Err(_) => return Err(PlistError::LintMissing),
        };

        if output.status.success() {
            Ok(())
        } else {
            Err(PlistError::Lint {
                code: output.status.code(),
                stderr: format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                ),
            })
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;

    const RAW_TEMPLATE: &str = include_str!("../../agent/com.nickcampbell.dev-path.plist");

    #[test]
    fn parse_accepts_raw_template_with_placeholder_tokens() {
        let sp = SystemPlist::new();
        let doc = sp
            .parse(RAW_TEMPLATE.as_bytes())
            .expect("parse raw template");
        assert_eq!(doc.bytes, RAW_TEMPLATE.as_bytes());
    }

    #[test]
    fn parse_rejects_malformed_bytes() {
        let sp = SystemPlist::new();
        let err = sp
            .parse(b"not a plist at all")
            .expect_err("expected parse error");
        assert!(matches!(err, PlistError::Parse(_)));
    }

    #[test]
    fn validate_renders_accepts_rendered_template() {
        let sp = SystemPlist::new();
        let rendered = RAW_TEMPLATE
            .replace("__BINARY_PATH__", "/tmp/fake/dev-path-agent")
            .replace("__LOG_DIR__", "/tmp/fake/logs");
        assert!(
            !rendered.contains("__"),
            "no placeholder tokens must remain"
        );
        sp.parse(rendered.as_bytes())
            .expect("parse rendered template");
        sp.validate_renders(rendered.as_bytes())
            .expect("validate_renders on rendered template");
    }

    #[test]
    fn validate_renders_rejects_malformed_bytes() {
        let sp = SystemPlist::new();
        let err = sp
            .validate_renders(b"<plist><this is not valid>")
            .expect_err("expected lint error");
        assert!(matches!(err, PlistError::Lint { .. }));
    }
}
