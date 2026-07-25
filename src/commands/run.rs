// src/commands/run.rs — the subcommand launchd invokes at login.
//
// Orchestrates the three-tier PATH computation (login-shell capture →
// curated existence-filtered list → hardcoded safe fallback), publishes
// the result via the `Launchctl` port, and logs the outcome. Every
// failure mode — a broken shell, an unreadable home directory, a
// malformed extra-paths file, a `setenv` error — degrades instead of
// propagating. `run()` always returns `ExitCode::SUCCESS`: launchd
// invokes this at login, and a non-zero exit here would leave the
// session with no PATH override at all, which is strictly worse than
// publishing the safe fallback.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context;

use crate::adapters::{homebrew, login_capture};
use crate::domain;
use crate::domain::error::DomainError;
use crate::domain::tier::{SAFE_FALLBACK_PATH, Tier};
use crate::logging::LogBuffer;
use crate::ports::{Env, Launchctl};

/// System directories appended unconditionally by `domain::path::build_path`.
/// This is the safety net referenced throughout the domain layer: these
/// entries survive even a completely empty home directory.
const SYSTEM_DIRS: &[&str] = &[
    "/usr/local/bin",
    "/System/Cryptexes/App/usr/bin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
    "/sbin",
    "/Library/Apple/usr/bin",
];

/// The computed PATH plan: the deduplicated entry list plus the tier
/// that produced it. `tier` is metadata for logging only — it never
/// changes what gets published.
///
/// `pub(crate)` alongside `compute_path` — the `print` subcommand (T16)
/// consumes both to compute-and-print without publishing.
pub(crate) struct PathPlan {
    entries: Vec<PathBuf>,
    tier: Tier,
}

impl PathPlan {
    /// The hardcoded tier-3 floor. Used whenever `compute_path` fails
    /// outright or the sanity check on its output fails.
    ///
    /// `pub(crate)` — the `print` subcommand (T16) needs the same
    /// fallback when its own `compute_path` call errors.
    pub(crate) fn safe_fallback() -> Self {
        Self {
            entries: SAFE_FALLBACK_PATH.split(':').map(PathBuf::from).collect(),
            tier: Tier::SafeFallback,
        }
    }

    /// The deduplicated PATH entry list. Read access for `print` (T16),
    /// which needs the entries without being able to reach the private
    /// field directly from a sibling module.
    pub(crate) fn entries(&self) -> &[PathBuf] {
        &self.entries
    }

    /// The tier that produced `entries`. `Tier` is `Copy`, so returning
    /// by value is cheaper than a reference and avoids a lifetime tie
    /// to `self`.
    pub(crate) const fn tier(&self) -> Tier {
        self.tier
    }
}

/// Compute and publish the PATH to the launchd user session.
///
/// Never fails: every fallible step is absorbed and logged, and the
/// function always returns `ExitCode::SUCCESS`.
pub fn run(env: &dyn Env, launchctl: &dyn Launchctl, log: &LogBuffer, dry_run: bool) -> ExitCode {
    // Best-effort, pre-init rotation so a long-idle log file doesn't
    // grow unbounded before the next write triggers rotation. Always
    // `Ok` by design (see `LogBuffer::rotate_if_needed` docs) — ignore
    // the result rather than adding error handling that can't fire.
    let _ = log.rotate_if_needed();

    let plan = compute_path(env).unwrap_or_else(|error| {
        tracing::error!(
            target: "dev_path::logs::run",
            error = %error,
            "path computation failed; using safe fallback"
        );
        PathPlan::safe_fallback()
    });

    // Defense-in-depth: `build_path` appends system dirs unconditionally,
    // so this should never fire on the success path. If it ever does —
    // a future refactor breaks that invariant, say — don't publish a
    // PATH that can't find /usr/bin.
    let path_string = domain::path::join_path(&plan.entries);
    let plan = if path_string.contains("/usr/bin") {
        plan
    } else {
        // Truncate before logging — this is an audit trail, not a place
        // to leak the full PATH (see the module-level privacy note).
        let path_summary: String = path_string.chars().take(40).collect();
        let sanity_err = DomainError::SanityCheckFailed { path_summary };
        tracing::error!(target: "dev_path::logs::run", error = %sanity_err, "forcing safe fallback");
        PathPlan::safe_fallback()
    };
    let path_string = domain::path::join_path(&plan.entries);

    // The full PATH never appears in the log — only its hash. A PATH
    // can leak details about installed tooling and usernames embedded
    // in home-relative entries.
    let path_hash = blake3::hash(path_string.as_bytes()).to_hex();
    tracing::info!(
        target: "dev_path::logs::run",
        tier = %plan.tier,
        entries = plan.entries.len(),
        path_hash = %path_hash,
        "path computed"
    );

    if dry_run {
        println!(
            "tier={} entries={} path={path_string}",
            plan.tier,
            plan.entries.len()
        );
        return ExitCode::SUCCESS;
    }

    match launchctl.setenv("PATH", &path_string) {
        Ok(()) => {
            tracing::info!(target: "dev_path::logs::run", tier = %plan.tier, "path published");
        }
        Err(error) => {
            tracing::error!(target: "dev_path::logs::run", error = %error, "setenv failed");
        }
    }
    ExitCode::SUCCESS
}

/// Pure orchestration: resolve env, capture the login shell's PATH,
/// build the curated list, fold in Homebrew keg-only bins, and merge.
///
/// `pub(crate)` rather than private — the `print` subcommand reuses
/// this to compute-and-print without publishing.
///
/// # Errors
///
/// Returns `Err` if any upstream step fails: an `Env` method errors, or
/// `domain::path::build_path` rejects a malformed extra-paths entry.
/// The caller (`run`) treats any `Err` as "force the safe fallback" —
/// callers should never pattern-match on the error variant.
pub(crate) fn compute_path(env: &dyn Env) -> anyhow::Result<PathPlan> {
    let home = env.home().context("resolving home directory")?;
    let shell = env.shell().context("resolving login shell")?;
    let timeout = env.timeout().context("resolving capture timeout")?;

    // `capture_login_path` never actually returns `Err` in practice
    // (see its own module docs: every failure mode collapses to
    // `Ok(None)`), but its signature is `Result<Option<String>,
    // DomainError>` — propagate via `?` rather than assuming success.
    let captured =
        login_capture::capture_login_path(&shell, timeout).context("login shell capture")?;

    let system_dirs: Vec<PathBuf> = SYSTEM_DIRS.iter().map(PathBuf::from).collect();
    let curated = domain::path::build_path(&home, &system_dirs).context("building curated path")?;

    let curated = homebrew::detect_prefix().map_or_else(
        || curated.clone(),
        |prefix| homebrew::with_prefix(curated.clone(), &prefix),
    );

    let captured_paths: Option<Vec<PathBuf>> = captured
        .as_deref()
        .map(|s| s.split(':').map(PathBuf::from).collect());

    let entries = domain::tier::merge(captured_paths.as_deref(), &curated);
    let tier = domain::tier::select_tier(captured.as_deref().map(Path::new));

    Ok(PathPlan { entries, tier })
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    use tracing_test::traced_test;

    use super::*;
    use crate::ports::env::MockEnv;
    use crate::ports::launchctl::{LaunchctlCall, LaunchctlError, MockLaunchctl};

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

    fn log_buffer_in(dir: &tempfile::TempDir) -> LogBuffer {
        LogBuffer::new(dir.path().join("agent.log"))
    }

    /// Extract the `value` of the first `Setenv { key: "PATH", .. }` call,
    /// if any. Avoids `calls[0]` indexing and `panic!` in match arms —
    /// both hard-denied by the project's clippy profile, even in tests.
    fn published_path(calls: &[LaunchctlCall]) -> Option<&str> {
        calls.iter().find_map(|c| match c {
            LaunchctlCall::Setenv { key, value } if key == "PATH" => Some(value.as_str()),
            _ => None,
        })
    }

    #[test]
    #[traced_test]
    fn happy_path_publishes_login_plus_curated() {
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = log_buffer_in(&log_dir);
        let launchctl = MockLaunchctl::new();

        let exit = run(&fx.env, &launchctl, &log, false);

        assert_eq!(exit, ExitCode::SUCCESS);
        let calls = launchctl.calls_snapshot();
        assert_eq!(
            calls.len(),
            1,
            "expected exactly one setenv call: {calls:?}"
        );
        let value = published_path(&calls);
        assert!(
            value.is_some_and(|v| v.contains(".cargo/bin") && v.contains("/usr/bin")),
            "calls: {calls:?}"
        );
        assert!(logs_contain("login-plus-curated"));
    }

    #[test]
    #[traced_test]
    fn capture_failure_still_publishes_curated_only() {
        // Multi-line garbage: fails `capture_login_path`'s newline
        // check, so it collapses to `None` and the run falls back to
        // the curated tier alone.
        let fx = fixture_with_shell("#!/bin/sh\nprintf 'garbage\\nmore garbage\\n'\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = log_buffer_in(&log_dir);
        let launchctl = MockLaunchctl::new();

        let exit = run(&fx.env, &launchctl, &log, false);

        assert_eq!(exit, ExitCode::SUCCESS);
        let calls = launchctl.calls_snapshot();
        assert_eq!(
            calls.len(),
            1,
            "expected exactly one setenv call: {calls:?}"
        );
        let value = published_path(&calls);
        assert!(
            value.is_some_and(|v| v.contains(".cargo/bin") && v.contains("/usr/bin")),
            "calls: {calls:?}"
        );
        assert!(logs_contain("curated-only"));
    }

    #[test]
    #[traced_test]
    fn sabotage_forces_safe_fallback() {
        // `env.home()` and `env.shell()` return `Err` outright (fields
        // left unset), so `compute_path` fails via `?` before it ever
        // touches the filesystem or spawns a shell. This exercises the
        // full-failure path deterministically.
        let env = MockEnv::new();
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = log_buffer_in(&log_dir);
        let launchctl = MockLaunchctl::new();

        let exit = run(&env, &launchctl, &log, false);

        assert_eq!(exit, ExitCode::SUCCESS);
        let calls = launchctl.calls_snapshot();
        assert_eq!(
            calls.len(),
            1,
            "expected exactly one setenv call: {calls:?}"
        );
        assert_eq!(
            published_path(&calls),
            Some(SAFE_FALLBACK_PATH),
            "calls: {calls:?}"
        );
        assert!(logs_contain("safe-fallback"));
    }

    #[test]
    #[traced_test]
    fn setenv_failure_still_returns_success_and_logs_error() {
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = log_buffer_in(&log_dir);
        let launchctl = MockLaunchctl::new();
        *launchctl.fail_setenv.lock().expect("lock") = Some(LaunchctlError::NonZeroExit {
            subcommand: "setenv".into(),
            code: Some(1),
            stderr: "boom".into(),
        });

        let exit = run(&fx.env, &launchctl, &log, false);

        assert_eq!(exit, ExitCode::SUCCESS);
        assert_eq!(launchctl.calls_snapshot().len(), 1);
        assert!(logs_contain("setenv failed"));
    }

    #[test]
    fn dry_run_makes_zero_launchctl_calls() {
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = log_buffer_in(&log_dir);
        let launchctl = MockLaunchctl::new();

        let exit = run(&fx.env, &launchctl, &log, true);

        assert_eq!(exit, ExitCode::SUCCESS);
        assert!(
            launchctl.calls_snapshot().is_empty(),
            "dry-run must not call launchctl"
        );
    }

    #[test]
    fn log_rotation_runs_at_startup() {
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log_path = log_dir.path().join("agent.log");
        // Pre-create an oversized log so `rotate_if_needed` has
        // something to rotate.
        let oversized = "x".repeat(100_001);
        fs::write(&log_path, &oversized).expect("seed oversized log");
        let log = LogBuffer::new(log_path.clone());
        let launchctl = MockLaunchctl::new();

        let exit = run(&fx.env, &launchctl, &log, false);

        assert_eq!(exit, ExitCode::SUCCESS);
        assert!(
            log_path.with_extension("old").exists(),
            "expected rotation to have produced a .old file"
        );
    }

    #[test]
    #[traced_test]
    fn tier_and_entry_count_are_logged_with_run_target() {
        let fx = fixture_with_shell("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\n");
        let log_dir = tempfile::tempdir().expect("log tempdir");
        let log = log_buffer_in(&log_dir);
        let launchctl = MockLaunchctl::new();

        let _ = run(&fx.env, &launchctl, &log, false);

        assert!(logs_contain("path computed"));
        assert!(logs_contain("login-plus-curated"));
    }
}
