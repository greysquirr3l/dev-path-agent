// src/commands/status.rs — T19 fills this in.

use std::process::ExitCode;

use crate::ports::{Env, Launchctl};

/// Stub status command. T19 replaces with the real status reporter.
pub fn status(_env: &dyn Env, _launchctl: &dyn Launchctl) -> ExitCode {
    ExitCode::SUCCESS
}
