// src/main.rs — binary entry. Wires clap + env into the command handlers.
// Business logic lives in commands/, not here.

use std::process::ExitCode;

use anyhow::Context;
use clap::Parser;

use dev_path::adapters::system_env::SystemEnv;
use dev_path::adapters::system_launchctl::SystemLaunchctl;
use dev_path::cli::Cli;
use dev_path::logging::LogBuffer;
use dev_path::ports::Env;

/// Run the dev-path-agent binary.
///
/// # Errors
///
/// Returns an error if argument parsing fails, adapter construction fails,
/// or the selected subcommand surfaces a domain or I/O error. The exit code
/// is the subcommand's `ExitCode`; any error that escapes is converted to a
/// non-zero exit by the runtime.
fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();

    let env = SystemEnv::from_env().context("resolving host environment")?;
    let launchctl_binary = env
        .launchctl_binary()
        .context("resolving launchctl binary path")?;
    let launchctl = SystemLaunchctl::new(launchctl_binary);

    let log_path = env.log_path().context("resolving log path")?;
    let log = LogBuffer::new(log_path);
    // Unlike `rotate_if_needed` (always `Ok`, swallowed everywhere else),
    // a failure to install the global subscriber here is a real startup
    // problem — surface it rather than running unobserved.
    log.init().context("initializing logging")?;

    // TODO(T17): construct the real Plist adapter here and thread it into
    // the install/uninstall dispatch once it exists.
    cli.run(&env, &launchctl, &log)
        .context("running dev-path-agent command")
}
