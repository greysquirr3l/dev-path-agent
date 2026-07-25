// src/commands/run.rs — T15 fills this in.

use std::process::ExitCode;

use crate::ports::{Env, Launchctl};

/// Stub run command. T15 replaces with the real orchestration.
pub fn run(_env: &dyn Env, _launchctl: &dyn Launchctl, _dry_run: bool) -> ExitCode {
    ExitCode::SUCCESS
}
