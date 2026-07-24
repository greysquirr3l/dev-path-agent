// src/commands/uninstall.rs — T18 fills this in.
#![allow(dead_code)]

use std::process::ExitCode;

/// Stub uninstall command. T18 replaces with the real uninstaller.
///
/// # Errors
///
/// Stub returns `Ok` unconditionally.
pub const fn uninstall(_dry_run: bool) -> anyhow::Result<ExitCode> {
    Ok(ExitCode::SUCCESS)
}
