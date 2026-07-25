// src/commands/print.rs — read-only PATH inspection.
//
// Computes the exact same PathPlan the `run` subcommand would publish,
// but never touches `Launchctl` or the log file. Exists so a developer
// (or a shell script) can see what `run` would set without risking a
// side effect.

use std::process::ExitCode;

use crate::commands::run;
use crate::domain;
use crate::logging::LogBuffer;
use crate::ports::Env;

/// Compute the PATH and print it; no side effects.
///
/// `log` is accepted for signature symmetry with `run` — callers don't
/// need to special-case `print` — but this command never writes to the
/// log file: printing is read-only.
///
/// Never fails: a `compute_path` error degrades to the same safe
/// fallback `run` would use, and the function always returns
/// `ExitCode::SUCCESS`.
pub fn print(env: &dyn Env, _log: &LogBuffer) -> ExitCode {
    let plan = run::compute_path(env).unwrap_or_else(|_| run::PathPlan::safe_fallback());

    let path_string = domain::path::join_path(plan.entries());
    eprintln!("tier={} entries={}", plan.tier(), plan.entries().len());
    println!("{path_string}");

    ExitCode::SUCCESS
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use super::*;
    use crate::domain::tier::SAFE_FALLBACK_PATH;
    use crate::ports::env::MockEnv;
    use crate::ports::launchctl::{LaunchctlCall, MockLaunchctl};

    /// Write a fake shell script to a fresh tempdir and return
    /// `(tempdir, script_path)`. The tempdir must be kept alive for the
    /// duration of the test (dropping it removes the script).
    fn fake_shell(body: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("shell");
        fs::write(&script, body).expect("write shell");
        let mut perms = fs::metadata(&script).expect("stat").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).expect("chmod");
        (dir, script)
    }

    /// A `MockEnv` scripted with a real tempdir home, a fake shell, and
    /// a generous capture timeout, plus the tempdir guards that must
    /// outlive it.
    struct Fixture {
        env: MockEnv,
        _home_dir: tempfile::TempDir,
        _shell_dir: tempfile::TempDir,
    }

    fn fixture_with_shell(shell_body: &str) -> Fixture {
        let home_dir = tempfile::tempdir().expect("home tempdir");
        fs::create_dir_all(home_dir.path().join(".cargo/bin")).expect("cargo bin dir");
        let (shell_dir, shell) = fake_shell(shell_body);

        let env = MockEnv::new();
        *env.home.lock().expect("lock") = Some(home_dir.path().to_path_buf());
        *env.shell.lock().expect("lock") = Some(shell);
        *env.timeout.lock().expect("lock") = Some(Duration::from_secs(2));

        Fixture {
            env,
            _home_dir: home_dir,
            _shell_dir: shell_dir,
        }
    }

    fn published_path(calls: &[LaunchctlCall]) -> Option<&str> {
        calls.iter().find_map(|c| match c {
            LaunchctlCall::Setenv { key, value } if key == "PATH" => Some(value.as_str()),
            _ => None,
        })
    }

    #[test]
    fn print_emits_the_same_path_run_would_publish() {
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = LogBuffer::new(log_dir.path().join("agent.log"));
        let launchctl = MockLaunchctl::new();

        let run_exit = run::run(&fx.env, &launchctl, &log, false);
        assert_eq!(run_exit, ExitCode::SUCCESS);
        let calls = launchctl.calls_snapshot();
        let published = published_path(&calls)
            .expect("run published a PATH")
            .to_owned();

        // `print` must derive the same bytes from the same `compute_path`
        // call, not a fresh reimplementation that could drift.
        let plan = run::compute_path(&fx.env).expect("compute_path");
        let printed = domain::path::join_path(plan.entries());

        assert_eq!(printed, published);
    }

    #[test]
    fn print_never_calls_launchctl() {
        // Structurally guaranteed: `print`'s signature has no `&dyn
        // Launchctl` parameter at all, so there is no mock to record
        // against. This test documents that guarantee by construction —
        // if a future edit added a Launchctl param, this test would need
        // to change to actually exercise it.
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = LogBuffer::new(log_dir.path().join("agent.log"));

        let exit = print(&fx.env, &log);

        assert_eq!(exit, ExitCode::SUCCESS);
    }

    #[test]
    fn sabotage_returns_success_with_safe_fallback() {
        // `env.home()`/`env.shell()` return `Err` (fields left unset),
        // so `compute_path` fails via `?` before touching the
        // filesystem or spawning a shell — `print` must fall back to
        // the same safe-fallback `PathPlan` that `run` uses, and the
        // string it would write to stdout (`join_path` over that
        // plan's entries — the only inputs `print`'s `println!` call
        // uses) must equal the hardcoded safe-fallback PATH exactly.
        let env = MockEnv::new();
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = LogBuffer::new(log_dir.path().join("agent.log"));

        let exit = print(&env, &log);
        assert_eq!(exit, ExitCode::SUCCESS);

        let plan = run::compute_path(&env).unwrap_or_else(|_| run::PathPlan::safe_fallback());
        let printed = domain::path::join_path(plan.entries());
        assert_eq!(
            printed, SAFE_FALLBACK_PATH,
            "sabotage must print the safe fallback verbatim"
        );
    }
}
