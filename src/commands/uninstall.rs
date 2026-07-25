// src/commands/uninstall.rs — T18 fills this in.

use std::process::ExitCode;

use crate::ports::{Env, Launchctl};

/// Stub uninstall command. T18 replaces with the real uninstaller.
pub fn uninstall(_env: &dyn Env, _launchctl: &dyn Launchctl, _dry_run: bool) -> ExitCode {
    ExitCode::SUCCESS
}
