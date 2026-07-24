// src/commands/install.rs — T17 fills this in.
#![allow(dead_code)]

use std::process::ExitCode;

/// Stub install command. T17 replaces with the real installer.
///
/// # Errors
///
/// Stub returns `Ok` unconditionally.
pub const fn install(_dry_run: bool) -> anyhow::Result<ExitCode> {
    Ok(ExitCode::SUCCESS)
}
