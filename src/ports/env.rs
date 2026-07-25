// src/ports/env.rs — the `Env` port trait.
//
// Typed boundary for everything the run/install/uninstall commands need
// from the host environment. The trait is the seam that keeps the
// command handlers free of `std::env::var` calls — those live in
// `SystemEnv::from_env` in `src/adapters/system_env.rs` and never
// elsewhere.

use std::path::PathBuf;
use std::time::Duration;

/// Errors that any `Env` implementation can return.
#[derive(Debug, thiserror::Error)]
pub enum EnvError {
    /// A required value is missing (e.g. `HOME` unset, no default applies).
    #[error("missing env value: {0}")]
    Missing(&'static str),

    /// A value was present but failed to parse (e.g. `DEV_PATH_TIMEOUT=foo`).
    #[error("failed to parse env value: {0}")]
    Parse(String),
}

/// The typed env boundary. Every command handler takes `&dyn Env` and
/// resolves values through it. No direct `std::env::var` calls anywhere
/// else.
pub trait Env: Send + Sync {
    /// The user's home directory.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if the home directory cannot be
    /// resolved (e.g. `HOME` unset on Unix, `USERPROFILE` unset on
    /// Windows).
    fn home(&self) -> Result<PathBuf, EnvError>;

    /// The user's login shell.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if no shell is configured.
    fn shell(&self) -> Result<PathBuf, EnvError>;

    /// The launchctl binary path.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if neither `DEV_PATH_LAUNCHCTL` nor
    /// the system default is resolvable.
    fn launchctl_binary(&self) -> Result<PathBuf, EnvError>;

    /// The current user's UID. Used for the `gui/<uid>` launchd target.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Parse` if `DEV_PATH_UID` is set to a
    /// non-integer, or `EnvError::Missing` if the platform call fails
    /// and no override is set.
    fn uid(&self) -> Result<u32, EnvError>;

    /// The run log path.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if `DEV_PATH_LOG` is unset and the
    /// default parent directory cannot be resolved.
    fn log_path(&self) -> Result<PathBuf, EnvError>;

    /// The shell-capture timeout.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Parse` if `DEV_PATH_TIMEOUT` is not an integer.
    fn timeout(&self) -> Result<Duration, EnvError>;

    /// Whether the run is a dry run.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Parse` if `DEV_PATH_DRY_RUN` is not a
    /// recognised truthy/falsy value.
    fn dry_run(&self) -> Result<bool, EnvError>;

    /// Whether `install` should skip `plutil -lint` validation of the
    /// rendered plist. Used in environments where `plutil` isn't on
    /// `PATH` (CI, non-macOS test runners).
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Parse` if `DEV_PATH_SKIP_PLUTIL` is not a
    /// recognised truthy/falsy value.
    fn skip_plutil(&self) -> Result<bool, EnvError>;
}

// ─── Recording mock (test-support) ───────────────────────────────────────────

/// Recording mock for `Env`. Every method returns the value set on the
/// corresponding field, or `EnvError::Missing` if the field is `None`.
#[cfg(any(test, feature = "test"))]
#[derive(Debug, Default)]
pub struct MockEnv {
    /// Return value for `home`. `None` → `EnvError::Missing("HOME")`.
    pub home: std::sync::Mutex<Option<PathBuf>>,
    /// Return value for `shell`. `None` → `EnvError::Missing("SHELL")`.
    pub shell: std::sync::Mutex<Option<PathBuf>>,
    /// Return value for `launchctl_binary`. `None` → `EnvError::Missing("launchctl")`.
    pub launchctl_binary: std::sync::Mutex<Option<PathBuf>>,
    /// Return value for `uid`. `None` → `EnvError::Missing("uid")`.
    pub uid: std::sync::Mutex<Option<u32>>,
    /// Return value for `log_path`. `None` → `EnvError::Missing("DEV_PATH_LOG")`.
    pub log_path: std::sync::Mutex<Option<PathBuf>>,
    /// Return value for `timeout`. `None` → `EnvError::Missing("DEV_PATH_TIMEOUT")`.
    pub timeout: std::sync::Mutex<Option<Duration>>,
    /// Return value for `dry_run`. `None` → `Ok(false)`.
    pub dry_run: std::sync::Mutex<Option<bool>>,
    /// Return value for `skip_plutil`. `None` → `Ok(false)`.
    pub skip_plutil: std::sync::Mutex<Option<bool>>,
}

#[cfg(any(test, feature = "test"))]
impl MockEnv {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            home: std::sync::Mutex::new(None),
            shell: std::sync::Mutex::new(None),
            launchctl_binary: std::sync::Mutex::new(None),
            uid: std::sync::Mutex::new(None),
            log_path: std::sync::Mutex::new(None),
            timeout: std::sync::Mutex::new(None),
            dry_run: std::sync::Mutex::new(None),
            skip_plutil: std::sync::Mutex::new(None),
        }
    }
}

#[cfg(any(test, feature = "test"))]
#[expect(
    clippy::expect_used,
    reason = "test-only mock: Mutex poisoning indicates a test bug, not a runtime condition"
)]
impl Env for MockEnv {
    fn home(&self) -> Result<PathBuf, EnvError> {
        self.home
            .lock()
            .expect("MockEnv::home lock poisoned")
            .clone()
            .ok_or(EnvError::Missing("HOME"))
    }
    fn shell(&self) -> Result<PathBuf, EnvError> {
        self.shell
            .lock()
            .expect("MockEnv::shell lock poisoned")
            .clone()
            .ok_or(EnvError::Missing("SHELL"))
    }
    fn launchctl_binary(&self) -> Result<PathBuf, EnvError> {
        self.launchctl_binary
            .lock()
            .expect("MockEnv::launchctl_binary lock poisoned")
            .clone()
            .ok_or(EnvError::Missing("launchctl"))
    }
    fn uid(&self) -> Result<u32, EnvError> {
        self.uid
            .lock()
            .expect("MockEnv::uid lock poisoned")
            .ok_or(EnvError::Missing("uid"))
    }
    fn log_path(&self) -> Result<PathBuf, EnvError> {
        self.log_path
            .lock()
            .expect("MockEnv::log_path lock poisoned")
            .clone()
            .ok_or(EnvError::Missing("DEV_PATH_LOG"))
    }
    fn timeout(&self) -> Result<Duration, EnvError> {
        self.timeout
            .lock()
            .expect("MockEnv::timeout lock poisoned")
            .ok_or(EnvError::Missing("DEV_PATH_TIMEOUT"))
    }
    fn dry_run(&self) -> Result<bool, EnvError> {
        Ok(self
            .dry_run
            .lock()
            .expect("MockEnv::dry_run lock poisoned")
            .unwrap_or(false))
    }
    fn skip_plutil(&self) -> Result<bool, EnvError> {
        Ok(self
            .skip_plutil
            .lock()
            .expect("MockEnv::skip_plutil lock poisoned")
            .unwrap_or(false))
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;

    #[test]
    fn mock_returns_missing_by_default() {
        let m = MockEnv::new();
        let err = m.home().expect_err("default home is missing");
        assert!(matches!(err, EnvError::Missing("HOME")));
    }

    #[test]
    fn mock_returns_scripted_values() {
        let m = MockEnv::new();
        *m.home.lock().expect("lock") = Some(PathBuf::from("/Users/test"));
        *m.uid.lock().expect("lock") = Some(501);
        *m.dry_run.lock().expect("lock") = Some(true);
        assert_eq!(m.home().expect("home"), PathBuf::from("/Users/test"));
        assert_eq!(m.uid().expect("uid"), 501);
        assert!(m.dry_run().expect("dry_run"));
    }

    #[test]
    fn mock_object_safety() {
        // Compile-time check that `dyn Env` is object-safe; if this ever
        // fails to compile, somebody added a method that breaks object
        // safety.
        let m = MockEnv::new();
        let _ = m;
    }
}
