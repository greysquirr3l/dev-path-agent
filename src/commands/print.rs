// src/commands/print.rs — T16 fills this in.
#![allow(dead_code)]

use std::process::ExitCode;

/// Stub print command. T16 replaces with the real implementation.
///
/// # Errors
///
/// Stub returns `Ok` unconditionally.
pub const fn print() -> anyhow::Result<ExitCode> {
    Ok(ExitCode::SUCCESS)
}
