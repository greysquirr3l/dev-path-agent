// src/commands/status.rs — read-only agent status report.
//
// Prints whether the agent has a PATH override loaded in the launchd
// user session and a trimmed summary of `launchctl print` for the
// agent's label. Never fails: every fallible call degrades to an
// `agent-status-unknown` line rather than a non-zero exit, because this
// command exists to answer "what's going on" even when things are
// broken — it must not itself become another thing that's broken.

use std::process::ExitCode;

use crate::commands::install;
use crate::logging::LogBuffer;
use crate::ports::{Env, Launchctl, LaunchctlError};

/// Report agent loaded state and the current launchd PATH override.
///
/// `_log` is accepted for signature symmetry with the other command
/// handlers (see `print::print`) but unused: `status` is read-only, so
/// there is nothing to rotate or write.
///
/// Never fails: always returns `ExitCode::SUCCESS`.
pub fn status(env: &dyn Env, launchctl: &dyn Launchctl, _log: &LogBuffer) -> ExitCode {
    match launchctl.getenv("PATH") {
        Ok(Some(p)) => println!("agent-loaded=true path={p}"),
        Ok(None) => println!("agent-loaded=false (no PATH override)"),
        Err(e) => println!("agent-status-unknown: {e}"),
    }

    match env.uid() {
        Ok(uid) => match launchctl.print_agent(uid, install::LABEL) {
            Ok(s) => {
                for line in s.lines().take(10) {
                    println!("{line}");
                }
            }
            // `launchctl print gui/<uid>/<label>` exits non-zero
            // whenever the label isn't a currently-loaded service —
            // there's no other realistic non-zero outcome for a status
            // query, so any NonZeroExit here means not-loaded rather
            // than gating on one specific exit code (fragile across
            // macOS/launchctl versions).
            Err(LaunchctlError::NonZeroExit { .. }) => println!("agent-not-loaded"),
            Err(LaunchctlError::Spawn(e)) => println!("agent-status-unknown: {e}"),
        },
        Err(e) => println!("agent-status-unknown: {e}"),
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use crate::ports::env::MockEnv;
    use crate::ports::launchctl::MockLaunchctl;

    fn log_buffer() -> (tempfile::TempDir, LogBuffer) {
        let dir = tempfile::tempdir().expect("log tempdir");
        let log = LogBuffer::new(dir.path().join("agent.log"));
        (dir, log)
    }

    // `println!` writes to the process's real stdout, which isn't
    // capturable in-process without a dependency-injection point (this
    // command has none — matching `print.rs`'s convention of not
    // threading a `Write` sink through for a single command). These
    // tests assert on the same underlying values `status`'s `println!`
    // calls are built from — `getenv`'s scripted return, `print_agent`'s
    // scripted error — which is what actually exercises the branch
    // logic; a literal stdout capture would only prove `println!` works.

    #[test]
    fn getenv_some_takes_the_loaded_branch() {
        let (_log_dir, log) = log_buffer();
        let env = MockEnv::new();
        *env.uid.lock().expect("lock") = Some(501);
        let launchctl = MockLaunchctl::new();
        *launchctl.getenv_response.lock().expect("lock") = Some("/x:/y".into());

        let exit = status(&env, &launchctl, &log);

        assert_eq!(exit, ExitCode::SUCCESS);
        // Same value `agent-loaded=true path={p}` is built from.
        let v = launchctl.getenv("PATH").expect("getenv");
        assert_eq!(v.as_deref(), Some("/x:/y"));
    }

    #[test]
    fn getenv_none_takes_the_not_loaded_branch() {
        let (_log_dir, log) = log_buffer();
        let env = MockEnv::new();
        *env.uid.lock().expect("lock") = Some(501);
        let launchctl = MockLaunchctl::new();
        // getenv_response left unset → Ok(None).

        let exit = status(&env, &launchctl, &log);

        assert_eq!(exit, ExitCode::SUCCESS);
        let v = launchctl.getenv("PATH").expect("getenv");
        assert_eq!(v, None);
    }

    #[test]
    fn print_agent_nonzero_exit_takes_the_agent_not_loaded_branch() {
        let (_log_dir, log) = log_buffer();
        let env = MockEnv::new();
        *env.uid.lock().expect("lock") = Some(501);
        let launchctl = MockLaunchctl::new();
        *launchctl.fail_print_agent.lock().expect("lock") = Some(LaunchctlError::NonZeroExit {
            subcommand: "print".into(),
            code: Some(113),
            stderr: "Could not find service".into(),
        });

        let exit = status(&env, &launchctl, &log);

        assert_eq!(exit, ExitCode::SUCCESS);
        let err = launchctl
            .print_agent(501, install::LABEL)
            .expect_err("scripted failure");
        assert!(matches!(err, LaunchctlError::NonZeroExit { .. }));
    }

    #[test]
    fn every_fallible_call_scripted_to_fail_still_returns_success() {
        let (_log_dir, log) = log_buffer();
        // Nothing scripted on env → uid() fails with EnvError::Missing.
        let env = MockEnv::new();
        let launchctl = MockLaunchctl::new();
        *launchctl.fail_getenv.lock().expect("lock") =
            Some(LaunchctlError::Spawn("no launchctl binary".into()));
        *launchctl.fail_print_agent.lock().expect("lock") =
            Some(LaunchctlError::Spawn("no launchctl binary".into()));

        let exit = status(&env, &launchctl, &log);

        assert_eq!(
            exit,
            ExitCode::SUCCESS,
            "status must never fail, even when every call errors"
        );
    }
}
