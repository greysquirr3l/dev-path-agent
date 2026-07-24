// src/commands/status.rs — T19 fills this in.
#![allow(dead_code)]

use std::process::ExitCode;

/// Stub status command. T19 replaces with the real status reporter.
///
/// # Errors
///
/// Stub returns `Ok` unconditionally.
pub const fn status() -> anyhow::Result<ExitCode> {
    Ok(ExitCode::SUCCESS)
}
