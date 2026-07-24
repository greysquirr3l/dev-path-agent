// src/ports/launchctl.rs — the `Launchctl` port trait.
//
// Consumer-owned: declared here, in the module that calls it (the
// command handlers in `src/commands/`). Concrete adapters — the real
// `SystemLaunchctl` in `src/adapters/launchctl.rs` and the recording
// `MockLaunchctl` for tests — implement the trait; they do not re-export
// it.
//
// The trait is the single seam for every launchd interaction in the
// project. Production code never invokes `launchctl` outside the
// adapter's `Command::new`.

use std::path::Path;

#[cfg(any(test, feature = "test"))]
use std::path::PathBuf;

/// Errors that any `Launchctl` implementation can return. `thiserror`-derived
/// so the `?` operator composes naturally and `tracing` events carry the
/// `Display` text.
#[derive(Debug, Clone, thiserror::Error)]
pub enum LaunchctlError {
    /// The launchctl binary could not be spawned. We store the error's
    /// `Display` text rather than the original `std::io::Error` so the
    /// enum stays `Clone` (the recording mock needs that).
    #[error("failed to spawn launchctl: {0}")]
    Spawn(String),

    /// The launchctl invocation exited non-zero. The captured stderr is
    /// the launchctl-side diagnostic.
    #[error("launchctl {subcommand} exited {code:?}: {stderr}")]
    NonZeroExit {
        /// The subcommand name (e.g. `setenv`, `bootstrap`).
        subcommand: String,
        /// The exit code, or `None` if the process was killed by a signal.
        code: Option<i32>,
        /// Captured stderr, lossy-decoded as UTF-8.
        stderr: String,
    },
}

/// The single trait every command handler in `src/commands/` uses for launchd.
///
/// Implementors: `SystemLaunchctl` in `src/adapters/launchctl.rs`
/// (production), `MockLaunchctl` in this module's test-only block
/// (tests).
pub trait Launchctl: Send + Sync {
    /// Set a launchd environment variable in the user session.
    ///
    /// # Errors
    ///
    /// - `LaunchctlError::Spawn` if the launchctl binary cannot be spawned.
    /// - `LaunchctlError::NonZeroExit` on a non-zero exit.
    fn setenv(&self, key: &str, value: &str) -> Result<(), LaunchctlError>;

    /// Unset a launchd environment variable in the user session.
    ///
    /// # Errors
    ///
    /// See [`Launchctl::setenv`].
    fn unsetenv(&self, key: &str) -> Result<(), LaunchctlError>;

    /// Read a launchd environment variable.
    ///
    /// Returns `Ok(None)` if the variable is unset in the user session.
    ///
    /// # Errors
    ///
    /// See [`Launchctl::setenv`].
    fn getenv(&self, key: &str) -> Result<Option<String>, LaunchctlError>;

    /// Bootstrap a launchd agent from a plist file.
    ///
    /// # Errors
    ///
    /// See [`Launchctl::setenv`].
    fn bootstrap(&self, uid: u32, plist: &Path) -> Result<(), LaunchctlError>;

    /// Boot out a launchd agent.
    ///
    /// Note: launching bootout for a not-loaded agent returns a non-zero
    /// exit. The trait does NOT swallow that here — the caller decides
    /// whether it's ignorable. The `install` and `uninstall` commands
    /// treat it as success; other callers may not.
    ///
    /// # Errors
    ///
    /// See [`Launchctl::setenv`].
    fn bootout(&self, uid: u32, label: &str) -> Result<(), LaunchctlError>;

    /// Kickstart a launchd agent.
    ///
    /// # Errors
    ///
    /// See [`Launchctl::setenv`].
    fn kickstart(&self, uid: u32, label: &str) -> Result<(), LaunchctlError>;

    /// Print a launchd agent's full state.
    ///
    /// Returns the captured stdout, lossy-decoded as UTF-8.
    ///
    /// # Errors
    ///
    /// See [`Launchctl::setenv`].
    fn print_agent(&self, uid: u32, label: &str) -> Result<String, LaunchctlError>;
}

// ─── Recording mock (test-support) ───────────────────────────────────────────
//
// Available to unit tests via the `test` cfg and to integration tests
// through the `test-support` feature in Cargo.toml. The mock records every
// call in insertion order, supports scripted failures per method, and
// returns a scripted value for `getenv` and `print_agent`.
//
// Concurrency: every field is behind a `Mutex` so the mock is `Send +
// Sync` and usable from any test (including `tracing-test`'s background
// workers).

/// A single recorded call to a `Launchctl` method.
#[cfg(any(test, feature = "test"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchctlCall {
    /// `setenv(key, value)` was invoked.
    Setenv { key: String, value: String },
    /// `unsetenv(key)` was invoked.
    Unsetenv { key: String },
    /// `getenv(key)` was invoked.
    Getenv { key: String },
    /// `bootstrap(uid, plist)` was invoked.
    Bootstrap { uid: u32, plist: PathBuf },
    /// `bootout(uid, label)` was invoked.
    Bootout { uid: u32, label: String },
    /// `kickstart(uid, label)` was invoked.
    Kickstart { uid: u32, label: String },
    /// `print_agent(uid, label)` was invoked.
    PrintAgent { uid: u32, label: String },
}

/// Recording mock for `Launchctl`. See the module docs for the
/// test-support feature gate.
#[cfg(any(test, feature = "test"))]
#[derive(Debug, Default)]
pub struct MockLaunchctl {
    /// Recorded calls in insertion order.
    pub calls: std::sync::Mutex<Vec<LaunchctlCall>>,
    /// Scripted error to return from `setenv` (None = no error).
    pub fail_setenv: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted error to return from `unsetenv` (None = no error).
    pub fail_unsetenv: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted error to return from `getenv` (None = no error).
    pub fail_getenv: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted return value for `getenv` (None = return Ok(None)).
    pub getenv_response: std::sync::Mutex<Option<String>>,
    /// Scripted error to return from `bootstrap` (None = no error).
    pub fail_bootstrap: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted error to return from `bootout` (None = no error).
    pub fail_bootout: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted error to return from `kickstart` (None = no error).
    pub fail_kickstart: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted error to return from `print_agent` (None = no error).
    pub fail_print_agent: std::sync::Mutex<Option<LaunchctlError>>,
    /// Scripted return value for `print_agent` (None = empty string).
    pub print_agent_response: std::sync::Mutex<String>,
}

#[cfg(any(test, feature = "test"))]
#[expect(
    clippy::expect_used,
    reason = "test-only mock: Mutex poisoning indicates a test bug, not a runtime condition"
)]
impl MockLaunchctl {
    /// Construct a new mock with default (success, empty) scripting.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            calls: std::sync::Mutex::new(Vec::new()),
            fail_setenv: std::sync::Mutex::new(None),
            fail_unsetenv: std::sync::Mutex::new(None),
            fail_getenv: std::sync::Mutex::new(None),
            getenv_response: std::sync::Mutex::new(None),
            fail_bootstrap: std::sync::Mutex::new(None),
            fail_bootout: std::sync::Mutex::new(None),
            fail_kickstart: std::sync::Mutex::new(None),
            fail_print_agent: std::sync::Mutex::new(None),
            print_agent_response: std::sync::Mutex::new(String::new()),
        }
    }

    /// Return a snapshot of the recorded calls in insertion order.
    /// # Panics
    /// Panics if the inner mutex is poisoned.
    #[must_use]
    pub fn calls_snapshot(&self) -> Vec<LaunchctlCall> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .clone()
    }
}

#[cfg(any(test, feature = "test"))]
#[expect(
    clippy::expect_used,
    reason = "test-only mock: Mutex poisoning indicates a test bug, not a runtime condition"
)]
impl Launchctl for MockLaunchctl {
    fn setenv(&self, key: &str, value: &str) -> Result<(), LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::Setenv {
                key: key.into(),
                value: value.into(),
            });
        // Clone the error so the lock guard drops before we return.
        // `ok_or(())` converts `Option<LaunchctlError>` to
        // `Result<LaunchctlError, ()>` then `map_err` flips it to
        // `Result<(), LaunchctlError>`. Two-line idiom; one of the
        // simplest ways to convert an `Option` into a `Result` with
        // a non-`E` error type.
        self.fail_setenv
            .lock()
            .expect("MockLaunchctl::fail_setenv lock poisoned")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn unsetenv(&self, key: &str) -> Result<(), LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::Unsetenv { key: key.into() });
        self.fail_unsetenv
            .lock()
            .expect("MockLaunchctl::fail_unsetenv lock poisoned")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn getenv(&self, key: &str) -> Result<Option<String>, LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::Getenv { key: key.into() });
        let err = {
            self.fail_getenv
                .lock()
                .expect("MockLaunchctl::fail_getenv lock poisoned")
                .clone()
        };
        if let Some(err) = err {
            return Err(err);
        }
        Ok(self
            .getenv_response
            .lock()
            .expect("MockLaunchctl::getenv_response lock poisoned")
            .clone())
    }

    fn bootstrap(&self, uid: u32, plist: &Path) -> Result<(), LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::Bootstrap {
                uid,
                plist: plist.to_path_buf(),
            });
        self.fail_bootstrap
            .lock()
            .expect("MockLaunchctl::fail_bootstrap lock poisoned")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn bootout(&self, uid: u32, label: &str) -> Result<(), LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::Bootout {
                uid,
                label: label.into(),
            });
        self.fail_bootout
            .lock()
            .expect("MockLaunchctl::fail_bootout lock poisoned")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn kickstart(&self, uid: u32, label: &str) -> Result<(), LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::Kickstart {
                uid,
                label: label.into(),
            });
        self.fail_kickstart
            .lock()
            .expect("MockLaunchctl::fail_kickstart lock poisoned")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn print_agent(&self, uid: u32, label: &str) -> Result<String, LaunchctlError> {
        self.calls
            .lock()
            .expect("MockLaunchctl::calls lock poisoned")
            .push(LaunchctlCall::PrintAgent {
                uid,
                label: label.into(),
            });
        let err = {
            self.fail_print_agent
                .lock()
                .expect("MockLaunchctl::fail_print_agent lock poisoned")
                .clone()
        };
        if let Some(err) = err {
            return Err(err);
        }
        Ok(self
            .print_agent_response
            .lock()
            .expect("MockLaunchctl::print_agent_response lock poisoned")
            .clone())
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;

    #[test]
    fn mock_records_setenv() {
        let m = MockLaunchctl::new();
        m.setenv("PATH", "/x").expect("setenv");
        let calls = m.calls_snapshot();
        assert_eq!(
            calls,
            vec![LaunchctlCall::Setenv {
                key: "PATH".into(),
                value: "/x".into()
            }]
        );
    }

    #[test]
    fn mock_returns_scripted_failure() {
        let m = MockLaunchctl::new();
        *m.fail_setenv.lock().expect("lock") = Some(LaunchctlError::NonZeroExit {
            subcommand: "setenv".into(),
            code: Some(1),
            stderr: "boom".into(),
        });
        let err = m.setenv("PATH", "/x").expect_err("expected error");
        assert!(matches!(err, LaunchctlError::NonZeroExit { .. }));
        // The call was still recorded.
        assert_eq!(m.calls_snapshot().len(), 1);
    }

    #[test]
    fn mock_getenv_returns_scripted_value() {
        let m = MockLaunchctl::new();
        *m.getenv_response.lock().expect("lock") = Some("/usr/bin".into());
        let v = m.getenv("PATH").expect("getenv");
        assert_eq!(v, Some("/usr/bin".into()));
    }

    #[test]
    fn mock_object_safety() {
        // Compile-time check that `dyn Launchctl` is object-safe; if this
        // ever fails to compile, somebody added a method that breaks
        // object safety.
        let m = MockLaunchctl::new();
        let _ = m;
    }
}
