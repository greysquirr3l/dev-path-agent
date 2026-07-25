// src/commands/uninstall.rs — clean, idempotent removal counterpart to
// `install`. No plist rendering/validation and no atomic-write dance:
// this command only deletes what `install` would have placed, using the
// exact same default-resolution logic so the two commands never
// disagree about which files belong to `LABEL`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context as _;

use crate::commands::install::{self, LABEL};
use crate::logging::LogBuffer;
use crate::ports::{Env, Launchctl, LaunchctlError};

/// Idempotent uninstall of the `LaunchAgent`, binary, and PATH override.
///
/// Like `install`, and unlike `run`, this is user-invoked and
/// interactive: a real, unrecovered failure returns `ExitCode::FAILURE`
/// with a clear stderr message.
pub fn uninstall(
    env: &dyn Env,
    launchctl: &dyn Launchctl,
    log: &LogBuffer,
    prefix: Option<PathBuf>,
    agent_dir: Option<PathBuf>,
    dry_run: bool,
) -> ExitCode {
    // Best-effort, mirrors `install`'s startup rotation — uninstall
    // writes through the same global `tracing` subscriber.
    let _ = log.rotate_if_needed();

    match uninstall_inner(env, launchctl, prefix, agent_dir, dry_run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(target: "dev_path::logs::uninstall", error = %e, "uninstall failed");
            eprintln!("uninstall failed: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// The real uninstall work.
///
/// # Errors
///
/// Returns `Err` if `launchctl bootout` fails to spawn, if removing an
/// installed file/directory fails for any reason other than
/// `io::ErrorKind::NotFound`, or if `launchctl unsetenv` fails.
fn uninstall_inner(
    env: &dyn Env,
    launchctl: &dyn Launchctl,
    prefix: Option<PathBuf>,
    agent_dir: Option<PathBuf>,
    dry_run: bool,
) -> anyhow::Result<()> {
    let home = env.home().context("resolving home directory")?;
    let uid = env.uid().context("resolving uid")?;
    let prefix = prefix.unwrap_or_else(|| install::default_prefix(&home));
    let agent_dir = agent_dir.unwrap_or_else(|| install::default_agent_dir(&home));

    let plist_dest = agent_dir.join(format!("{LABEL}.plist"));
    let bak_path = plist_dest.with_extension("plist.bak");
    let binary_dest = prefix.join(install::BINARY_NAME);

    let log_path = env.log_path().context("resolving log path")?;
    let log_dir = log_path
        .parent()
        .map(Path::to_path_buf)
        .context("log path has no parent directory")?;

    if dry_run {
        println!("dev-path-agent uninstall --dry-run — no changes will be made:");
        println!("  launchctl bootout gui/{uid} {LABEL}");
        println!("  remove plist:  {}", plist_dest.display());
        println!("  remove backup: {}", bak_path.display());
        println!("  remove prefix: {}", prefix.display());
        println!("  binary:        {}", binary_dest.display());
        println!("  launchctl unsetenv PATH");
        println!("  logs at {} are preserved", log_dir.display());
        return Ok(());
    }

    if let Err(err) = launchctl.bootout(uid, LABEL) {
        match err {
            // Not-loaded is the expected, fine outcome when nothing was
            // installed or the agent was already booted out.
            LaunchctlError::NonZeroExit { .. } => {
                tracing::debug!(
                    target: "dev_path::logs::uninstall",
                    error = %err,
                    "bootout: agent wasn't loaded (expected)"
                );
            }
            LaunchctlError::Spawn(_) => {
                return Err(err).context("launchctl bootout");
            }
        }
    }

    let plist_removed = remove_file_if_exists(&plist_dest).context("removing plist")?;
    let _ = remove_file_if_exists(&bak_path).context("removing plist backup")?;
    let prefix_removed = remove_dir_if_exists(&prefix).context("removing prefix directory")?;

    // Always issued, even in the nothing-installed case — clearing the
    // launchd PATH override is the point of uninstall regardless of
    // whether any files were found.
    launchctl
        .unsetenv("PATH")
        .context("launchctl unsetenv PATH")?;

    if plist_removed || prefix_removed {
        println!("dev-path-agent uninstalled.");
        if plist_removed {
            println!("  removed plist: {}", plist_dest.display());
        }
        if prefix_removed {
            println!("  removed prefix: {}", prefix.display());
        }
    } else {
        println!("dev-path-agent: nothing was installed; PATH override cleared.");
    }
    println!("  log files at {} are preserved.", log_dir.display());

    Ok(())
}

/// Remove a file, tolerating `NotFound`. Returns whether the file
/// actually existed (and was removed), for the "was anything installed"
/// summary bookkeeping.
///
/// # Errors
///
/// Returns `Err` for any I/O error other than `NotFound`.
fn remove_file_if_exists(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Remove a directory tree, tolerating `NotFound`. Returns whether the
/// directory actually existed (and was removed).
///
/// # Errors
///
/// Returns `Err` for any I/O error other than `NotFound`.
fn remove_dir_if_exists(path: &Path) -> io::Result<bool> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use crate::commands::install::install;
    use crate::ports::env::MockEnv;
    use crate::ports::launchctl::{LaunchctlCall, LaunchctlError, MockLaunchctl};
    use crate::ports::plist::MockPlist;

    /// Everything a test needs: a `MockEnv` pointed at fresh tempdirs
    /// for `home`/`prefix`/`agent_dir`/`log`, plus the tempdir guards
    /// that must outlive the test. Mirrors `install`'s own fixture.
    struct Fixture {
        env: MockEnv,
        prefix: PathBuf,
        agent_dir: PathBuf,
        _home_dir: tempfile::TempDir,
        _prefix_dir: tempfile::TempDir,
        _agent_dir: tempfile::TempDir,
        _log_dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let home_dir = tempfile::tempdir().expect("home tempdir");
        let prefix_dir = tempfile::tempdir().expect("prefix tempdir");
        let agent_dir_dir = tempfile::tempdir().expect("agent_dir tempdir");
        let log_dir = tempfile::tempdir().expect("log tempdir");

        let prefix = prefix_dir.path().join("prefix");
        let agent_dir = agent_dir_dir.path().join("agent");

        let env = MockEnv::new();
        *env.home.lock().expect("lock") = Some(home_dir.path().to_path_buf());
        *env.uid.lock().expect("lock") = Some(501);
        *env.log_path.lock().expect("lock") = Some(log_dir.path().join("dev-path-agent.log"));
        *env.skip_plutil.lock().expect("lock") = Some(true);

        Fixture {
            env,
            prefix,
            agent_dir,
            _home_dir: home_dir,
            _prefix_dir: prefix_dir,
            _agent_dir: agent_dir_dir,
            _log_dir: log_dir,
        }
    }

    fn log_buffer_in(dir: &tempfile::TempDir) -> LogBuffer {
        LogBuffer::new(dir.path().join("agent.log"))
    }

    fn passing_launchctl() -> MockLaunchctl {
        let lc = MockLaunchctl::new();
        *lc.getenv_response.lock().expect("lock") = Some("/usr/bin:/bin".into());
        lc
    }

    #[test]
    fn install_then_uninstall_removes_everything() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);

        let install_launchctl = passing_launchctl();
        let plist = MockPlist::new();
        let install_exit = install(
            &fx.env,
            &install_launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );
        assert_eq!(
            install_exit,
            ExitCode::SUCCESS,
            "precondition: install must succeed"
        );

        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        assert!(
            plist_dest.exists(),
            "precondition: plist must exist after install"
        );
        assert!(
            fx.prefix.exists(),
            "precondition: prefix dir must exist after install"
        );

        let uninstall_launchctl = MockLaunchctl::new();
        let exit = uninstall(
            &fx.env,
            &uninstall_launchctl,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(exit, ExitCode::SUCCESS);
        assert!(!plist_dest.exists(), "plist must be removed");
        assert!(!fx.prefix.exists(), "prefix dir must be removed");

        let calls = uninstall_launchctl.calls_snapshot();
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, LaunchctlCall::Bootout { label, .. } if label == LABEL)),
            "expected a Bootout call: {calls:?}"
        );
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, LaunchctlCall::Unsetenv { key } if key == "PATH")),
            "expected an Unsetenv PATH call: {calls:?}"
        );
    }

    #[test]
    fn uninstall_on_clean_state_succeeds_and_still_unsets_path() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl = MockLaunchctl::new();

        // Nothing ever installed: fx.prefix / fx.agent_dir don't exist.
        let exit = uninstall(
            &fx.env,
            &launchctl,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(exit, ExitCode::SUCCESS);
        let calls = launchctl.calls_snapshot();
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, LaunchctlCall::Unsetenv { key } if key == "PATH")),
            "unsetenv PATH must be issued even with nothing installed: {calls:?}"
        );
    }

    #[test]
    fn uninstall_twice_in_a_row_both_succeed() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);

        let launchctl1 = passing_launchctl();
        let plist = MockPlist::new();
        let install_exit = install(
            &fx.env,
            &launchctl1,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );
        assert_eq!(
            install_exit,
            ExitCode::SUCCESS,
            "precondition: install must succeed"
        );

        let uninstall_launchctl_1 = MockLaunchctl::new();
        let exit1 = uninstall(
            &fx.env,
            &uninstall_launchctl_1,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );
        assert_eq!(exit1, ExitCode::SUCCESS, "first uninstall must succeed");

        let uninstall_launchctl_2 = MockLaunchctl::new();
        let exit2 = uninstall(
            &fx.env,
            &uninstall_launchctl_2,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );
        assert_eq!(
            exit2,
            ExitCode::SUCCESS,
            "second uninstall (already clean) must also succeed"
        );
    }

    #[test]
    fn dry_run_makes_zero_mutations() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);

        // Pre-seed a plist and prefix dir so we can prove dry-run leaves
        // them untouched.
        fs::create_dir_all(&fx.agent_dir).expect("pre-create agent_dir");
        fs::create_dir_all(&fx.prefix).expect("pre-create prefix");
        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        fs::write(&plist_dest, b"<plist>seed</plist>").expect("seed plist");

        let launchctl = MockLaunchctl::new();
        let exit = uninstall(
            &fx.env,
            &launchctl,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            true,
        );

        assert_eq!(exit, ExitCode::SUCCESS);
        assert!(
            launchctl.calls_snapshot().is_empty(),
            "dry-run must not call launchctl"
        );
        assert!(plist_dest.exists(), "dry-run must not remove the plist");
        assert!(
            fx.prefix.exists(),
            "dry-run must not remove the prefix directory"
        );
    }

    #[test]
    fn unsetenv_failure_is_a_real_error_not_swallowed() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);

        let launchctl = MockLaunchctl::new();
        *launchctl.fail_unsetenv.lock().expect("lock") = Some(LaunchctlError::NonZeroExit {
            subcommand: "unsetenv".into(),
            code: Some(1),
            stderr: "boom".into(),
        });

        let exit = uninstall(
            &fx.env,
            &launchctl,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(
            exit,
            ExitCode::FAILURE,
            "an unsetenv failure is not the documented bootout NonZeroExit case and must propagate"
        );
    }
}
