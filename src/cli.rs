// src/cli.rs — clap derive argument parsing and dispatch. Five subcommands;
// implementations live in the per-command modules under src/commands/.

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::logging::LogBuffer;
use crate::ports::{Env, Launchctl, Plist};

/// `<crate-version> (<git-sha>)` — the `--version` string this binary reports.
///
/// `DEV_PATH_AGENT_GIT_SHA` is set at compile time by `build.rs` (short SHA
/// of the commit `HEAD` pointed at, or `"unknown"` when git metadata wasn't
/// available at build time). The sha carries a `-dirty` suffix (e.g.
/// `f3630c5f2aeb-dirty`) when the working tree had uncommitted changes at
/// build time, so a binary built from a locally-edited checkout (e.g.
/// `cargo install --path` during development) doesn't misreport a sha that
/// looks authoritative but doesn't actually describe what was compiled.
/// Useful for a `LaunchAgent` binary in particular: `status`/logs can be
/// cross-referenced against the exact commit an installed agent is running,
/// not just a crate version that may not have changed between commits.
pub const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("DEV_PATH_AGENT_GIT_SHA"),
    ")"
);

/// dev-path-agent — exports a complete developer PATH to launchd at login.
#[derive(Parser, Debug)]
#[command(name = "dev-path-agent", version = VERSION, about)]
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
    //
    // Plain `bool` + `action = SetTrue` so `--dry-run` works as a bare
    // flag and `DEV_PATH_DRY_RUN` accepts clap's boolish env values
    // (true/false/1/0/yes/no, case-insensitive). Adding
    // `default_value_t = false` here would switch clap-derive to
    // `ArgAction::Set`, which demands a literal `--dry-run true` and
    // rejects `DEV_PATH_DRY_RUN=1` outright — a documented clap-derive
    // gotcha, not a style choice.
    #[arg(
        long,
        env = "DEV_PATH_DRY_RUN",
        action = clap::ArgAction::SetTrue,
        value_parser = clap::builder::BoolishValueParser::new()
    )]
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
    /// Dispatch to the selected subcommand, threading the adapters
    /// constructed once in `main.rs` down into the command implementation.
    ///
    /// # Errors
    ///
    /// Returns an error if the underlying subcommand fails. Each subcommand
    /// is responsible for mapping domain errors to user-facing messages via
    /// `anyhow::Context`.
    pub fn run(
        &self,
        env: &dyn Env,
        launchctl: &dyn Launchctl,
        plist: &dyn Plist,
        log: &LogBuffer,
    ) -> anyhow::Result<ExitCode> {
        let exit = match &self.command {
            Command::Run(c) => crate::commands::run::run(env, launchctl, log, c.common.dry_run),
            Command::Print(_c) => crate::commands::print::print(env, log),
            Command::Install(c) => crate::commands::install::install(
                env,
                launchctl,
                plist,
                log,
                c.prefix.clone(),
                c.agent_dir.clone(),
                c.common.dry_run,
            ),
            Command::Uninstall(c) => crate::commands::uninstall::uninstall(
                env,
                launchctl,
                log,
                c.prefix.clone(),
                c.agent_dir.clone(),
                c.common.dry_run,
            ),
            Command::Status(_) => crate::commands::status::status(env, launchctl, log),
        };
        Ok(exit)
    }
}
