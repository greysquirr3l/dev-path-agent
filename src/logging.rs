// src/logging.rs — tracing subscriber + atomic log rotation. Filled in
// by T14. Stub exists so the crate compiles and preflight passes.

#![allow(dead_code)]

use std::path::PathBuf;

/// Default maximum log size in bytes before rotation.
pub const DEFAULT_MAX_LOG_BYTES: u64 = 100_000;

/// Log buffer handle; constructed by main and passed to commands.
#[derive(Debug, Clone)]
pub struct LogBuffer {
    pub path: PathBuf,
    pub max_bytes: u64,
}

impl LogBuffer {
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self {
            path,
            max_bytes: DEFAULT_MAX_LOG_BYTES,
        }
    }
}
