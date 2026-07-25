// src/commands/install.rs — T17 fills this in.

use std::process::ExitCode;

use crate::ports::{Env, Launchctl};

/// Stub install command. T17 replaces with the real installer.
pub fn install(_env: &dyn Env, _launchctl: &dyn Launchctl, _dry_run: bool) -> ExitCode {
    ExitCode::SUCCESS
}
