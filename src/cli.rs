// src/cli.rs — clap derive skeleton. Five subcommands; full implementation
// lands in the per-command modules.

use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// dev-path-agent — exports a complete developer PATH to launchd at login.
#[derive(Parser, Debug)]
#[command(name = "dev-path-agent", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Compute and publish the PATH to the launchd user session.
    Run(CliRun),
    /// Compute the PATH and print it; no side effects.
    Print(CliPrint),
    /// Idempotent install of the `LaunchAgent` and binary.
    Install(CliInstall),
    /// Remove the `LaunchAgent`, binary, and PATH override.
    Uninstall(CliUninstall),
    /// Show loaded state and the current launchd PATH.
    Status(CliStatus),
}

#[derive(Parser, Debug)]
pub struct CommonOpts {
    /// Skip mutations; print what would happen.
    #[arg(long, env = "DEV_PATH_DRY_RUN", default_value_t = false)]
    pub dry_run: bool,
}

#[derive(Parser, Debug)]
pub struct CliRun {
    #[command(flatten)]
    pub common: CommonOpts,
}

#[derive(Parser, Debug)]
pub struct CliPrint {
    #[command(flatten)]
    pub common: CommonOpts,
}

#[derive(Parser, Debug)]
pub struct CliInstall {
    #[command(flatten)]
    pub common: CommonOpts,
    /// Override the install prefix.
    #[arg(long, env = "DEV_PATH_PREFIX")]
    pub prefix: Option<std::path::PathBuf>,
    /// Override the `LaunchAgents` directory.
    #[arg(long, env = "DEV_PATH_AGENT_DIR")]
    pub agent_dir: Option<std::path::PathBuf>,
}

#[derive(Parser, Debug)]
pub struct CliUninstall {
    #[command(flatten)]
    pub common: CommonOpts,
    /// Override the install prefix.
    #[arg(long, env = "DEV_PATH_PREFIX")]
    pub prefix: Option<std::path::PathBuf>,
    /// Override the `LaunchAgents` directory.
    #[arg(long, env = "DEV_PATH_AGENT_DIR")]
    pub agent_dir: Option<std::path::PathBuf>,
}

#[derive(Parser, Debug)]
pub struct CliStatus {}

impl Cli {
    /// Dispatch to the selected subcommand.
    ///
    /// # Errors
    ///
    /// Returns an error if the underlying subcommand fails. Each subcommand
    /// is responsible for mapping domain errors to user-facing messages via
    /// `anyhow::Context`.
    pub const fn run(&self) -> anyhow::Result<ExitCode> {
        match &self.command {
            Command::Run(c) => crate::commands::run::run(c.common.dry_run),
            Command::Print(_c) => crate::commands::print::print(),
            Command::Install(c) => crate::commands::install::install(c.common.dry_run),
            Command::Uninstall(c) => crate::commands::uninstall::uninstall(c.common.dry_run),
            Command::Status(_) => crate::commands::status::status(),
        }
    }
}
