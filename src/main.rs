// src/main.rs — binary entry. Wires clap + env into the command handlers.
// Business logic lives in commands/, not here.

use std::process::ExitCode;

use anyhow::Context;
use clap::Parser;

use dev_path::cli::Cli;

/// Run the dev-path-agent binary.
///
/// # Errors
///
/// Returns an error if argument parsing fails or the selected subcommand
/// surfaces a domain or I/O error. The exit code is the subcommand's
/// `ExitCode`; any error that escapes is converted to a non-zero exit by
/// the runtime.
fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    cli.run().context("running dev-path-agent command")
}
