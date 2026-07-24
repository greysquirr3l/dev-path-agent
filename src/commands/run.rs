// src/commands/run.rs — T15 fills this in.
#![allow(dead_code)]

use std::process::ExitCode;

/// Stub run command. T15 replaces with the real orchestration.
///
/// # Errors
///
/// Stub returns `Ok` unconditionally.
pub const fn run(_dry_run: bool) -> anyhow::Result<ExitCode> {
    Ok(ExitCode::SUCCESS)
}
