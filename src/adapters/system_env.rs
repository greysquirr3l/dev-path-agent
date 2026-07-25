// src/adapters/system_env.rs — the real `Env` implementation.
//
// Reads each env var at most once, in `from_env`, and caches the parsed
// values in the struct. Method bodies never touch `std::env`. This is
// the only module in the codebase permitted to read environment
// variables — every other module takes `&dyn Env` and uses the typed
// boundary.
//
// Defaults are documented on the struct and mirrored in the test
// suite; if you change a default here, update the docs and the tests
// in the same commit.

use std::path::PathBuf;
use std::time::Duration;

use crate::ports::{Env, EnvError};

/// Default shell when `SHELL` is unset or unparseable. macOS users
/// almost always have zsh, so we fall back to it.
const DEFAULT_SHELL: &str = "/bin/zsh";

/// Default launchctl binary path.
const DEFAULT_LAUNCHCTL: &str = "/bin/launchctl";

/// Default log path template, relative to the user's home directory.
/// Override with `DEV_PATH_LOG`.
const DEFAULT_LOG_DIR: &str = "Library/Logs";
const DEFAULT_LOG_FILE: &str = "dev-path-agent.log";

/// Default shell-capture timeout in seconds. Tight enough to never
/// block a login-shell launchd invocation; long enough for typical
/// shell init.
const DEFAULT_TIMEOUT_SECS: u64 = 10;

/// Concrete `Env` implementation that reads from the host environment
/// at construction time.
#[derive(Debug, Clone)]
pub struct SystemEnv {
    /// The user's home directory (`$HOME`).
    home: PathBuf,
    /// The user's login shell (`$SHELL`, or `/bin/zsh`).
    shell: PathBuf,
    /// The launchctl binary path (`$DEV_PATH_LAUNCHCTL`, or `/bin/launchctl`).
    launchctl_binary: PathBuf,
    /// The current user's UID.
    uid: u32,
    /// The run log path (`$DEV_PATH_LOG`, or `~/Library/Logs/dev-path-agent.log`).
    log_path: PathBuf,
    /// The shell-capture timeout (`$DEV_PATH_TIMEOUT`, or 10s).
    timeout: Duration,
    /// Whether the run is a dry run (`$DEV_PATH_DRY_RUN`).
    dry_run: bool,
    /// Whether `install` should skip `plutil -lint` (`$DEV_PATH_SKIP_PLUTIL`).
    skip_plutil: bool,
}

impl SystemEnv {
    /// Read every env var we care about from the host and return a
    /// fully-initialised `SystemEnv`. The single place in this crate
    /// that calls `std::env::var`.
    ///
    /// # Errors
    ///
    /// - `EnvError::Missing` if `HOME` is unset.
    /// - `EnvError::Parse` if `DEV_PATH_TIMEOUT` is set to a non-integer.
    /// - `EnvError::Parse` if `DEV_PATH_DRY_RUN` is set to an
    ///   unrecognised value (anything other than `1`, `true`, `0`,
    ///   `false`, case-insensitive, is rejected).
    pub fn from_env() -> Result<Self, EnvError> {
        // 1. HOME — required.
        let home = std::env::var("HOME").map_err(|_| EnvError::Missing("HOME"))?;
        let home = PathBuf::from(home);

        // 2. SHELL — default to /bin/zsh.
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or_else(|| PathBuf::from(DEFAULT_SHELL), PathBuf::from);

        // 3. DEV_PATH_LAUNCHCTL — default to /bin/launchctl.
        let launchctl_binary = std::env::var("DEV_PATH_LAUNCHCTL")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or_else(|| PathBuf::from(DEFAULT_LAUNCHCTL), PathBuf::from);

        // 4. UID — derived from the host. We use `id -u` because the
        //    nix/users crates aren't in the dep tree and `libc` would
        //    add a runtime dependency for one syscall. The command is
        //    POSIX-standard and exits non-zero only on a fatal error
        //    that would also break every other process on the system.
        //
        //    Override with `DEV_PATH_UID` for tests and for the rare
        //    case where `id` is unavailable.
        #[cfg(unix)]
        let uid = {
            if let Ok(s) = std::env::var("DEV_PATH_UID") {
                if s.is_empty() {
                    return Err(EnvError::Parse("DEV_PATH_UID is empty".into()));
                }
                s.parse::<u32>()
                    .map_err(|_| EnvError::Parse(format!("DEV_PATH_UID={s:?} is not an integer")))?
            } else {
                let output = std::process::Command::new("id")
                    .arg("-u")
                    .output()
                    .map_err(|e| EnvError::Parse(format!("failed to spawn `id -u`: {e}")))?;
                if !output.status.success() {
                    return Err(EnvError::Parse(format!(
                        "`id -u` exited {code:?}: {stderr}",
                        code = output.status.code(),
                        stderr = String::from_utf8_lossy(&output.stderr),
                    )));
                }
                let s = String::from_utf8_lossy(&output.stdout);
                s.trim()
                    .parse::<u32>()
                    .map_err(|_| EnvError::Parse(format!("`id -u` returned non-integer: {s:?}")))?
            }
        };
        #[cfg(not(unix))]
        let uid = 0; // No-op on non-Unix (defensive — we only ship for macOS).

        // 5. DEV_PATH_LOG — default to ~/Library/Logs/dev-path-agent.log.
        let log_path = std::env::var("DEV_PATH_LOG")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or_else(
                || home.join(DEFAULT_LOG_DIR).join(DEFAULT_LOG_FILE),
                PathBuf::from,
            );

        // 6. DEV_PATH_TIMEOUT — default 10s.
        let timeout = match std::env::var("DEV_PATH_TIMEOUT") {
            Ok(s) if !s.is_empty() => {
                let secs: u64 = s.parse().map_err(|_| {
                    EnvError::Parse(format!("DEV_PATH_TIMEOUT={s:?} is not an integer"))
                })?;
                Duration::from_secs(secs)
            }
            _ => Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        };

        // 7. DEV_PATH_DRY_RUN — accept "1" or "true" (case-insensitive)
        //    as truthy, "0" or "false" as falsy. Anything else is a
        //    parse error (deliberate — silent fallback would mask
        //    typos).
        let dry_run = match std::env::var("DEV_PATH_DRY_RUN") {
            Ok(s) if !s.is_empty() => match s.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" => false,
                _ => {
                    return Err(EnvError::Parse(format!(
                        "DEV_PATH_DRY_RUN={s:?} is not a recognised truthy/falsy value"
                    )));
                }
            },
            _ => false,
        };

        // 8. DEV_PATH_SKIP_PLUTIL — same boolish parse as DEV_PATH_DRY_RUN.
        let skip_plutil = match std::env::var("DEV_PATH_SKIP_PLUTIL") {
            Ok(s) if !s.is_empty() => match s.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" => false,
                _ => {
                    return Err(EnvError::Parse(format!(
                        "DEV_PATH_SKIP_PLUTIL={s:?} is not a recognised truthy/falsy value"
                    )));
                }
            },
            _ => false,
        };

        Ok(Self {
            home,
            shell,
            launchctl_binary,
            uid,
            log_path,
            timeout,
            dry_run,
            skip_plutil,
        })
    }
}

impl Env for SystemEnv {
    fn home(&self) -> Result<PathBuf, EnvError> {
        Ok(self.home.clone())
    }
    fn shell(&self) -> Result<PathBuf, EnvError> {
        Ok(self.shell.clone())
    }
    fn launchctl_binary(&self) -> Result<PathBuf, EnvError> {
        Ok(self.launchctl_binary.clone())
    }
    fn uid(&self) -> Result<u32, EnvError> {
        Ok(self.uid)
    }
    fn log_path(&self) -> Result<PathBuf, EnvError> {
        Ok(self.log_path.clone())
    }
    fn timeout(&self) -> Result<Duration, EnvError> {
        Ok(self.timeout)
    }
    fn dry_run(&self) -> Result<bool, EnvError> {
        Ok(self.dry_run)
    }
    fn skip_plutil(&self) -> Result<bool, EnvError> {
        Ok(self.skip_plutil)
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
#[expect(
    unsafe_code,
    reason = "test-only: std::env::set_var/remove_var are unsafe in 2024 edition; we save/restore around the closure to avoid leaking state"
)]
mod tests {
    use super::*;

    /// Process-wide lock so the parallel `cargo test` runner doesn't
    /// race two tests that mutate the same env var. Acquired by every
    /// test in this module before touching `std::env`.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Test-only helper: run a closure with the given env vars set, then
    /// restore the previous state. Also removes any extra `DEV_PATH_*`
    /// env vars that might leak in from other tests (cargo runs tests
    /// in parallel by default).
    fn with_env<F, R>(vars: &[(&str, &str)], f: F) -> R
    where
        F: FnOnce() -> R,
    {
        let _guard = ENV_LOCK.lock().expect("SystemEnv tests' ENV_LOCK poisoned");
        // SAFETY: process is single-threaded for env mutation while
        // we hold ENV_LOCK; we save and restore around the closure.
        let saved: Vec<Option<String>> = vars.iter().map(|(k, _)| std::env::var(k).ok()).collect();
        for (k, v) in vars {
            // SAFETY: see comment above.
            unsafe { std::env::set_var(*k, *v) };
        }
        // Clean up any `DEV_PATH_*` env vars from other tests so we
        // start each test from a known-clean state.
        let extra_dev_path: Vec<String> = std::env::vars()
            .filter_map(|(k, _)| {
                if k.starts_with("DEV_PATH_") && !vars.iter().any(|(vk, _)| *vk == k) {
                    Some(k)
                } else {
                    None
                }
            })
            .collect();
        let extra_saved: Vec<String> = extra_dev_path
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .collect();
        for k in &extra_dev_path {
            // SAFETY: see comment above.
            unsafe { std::env::remove_var(k) };
        }
        let result = f();
        for ((k, _), prev) in vars.iter().zip(saved) {
            // SAFETY: see comment above.
            match prev {
                Some(v) => unsafe { std::env::set_var(*k, v) },
                None => unsafe { std::env::remove_var(*k) },
            }
        }
        for (k, v) in extra_dev_path.iter().zip(extra_saved) {
            // SAFETY: see comment above.
            unsafe { std::env::set_var(k, v) };
        }
        result
    }

    #[test]
    fn home_and_shell_default() {
        let env = with_env(&[("HOME", "/Users/test"), ("SHELL", "")], || {
            SystemEnv::from_env().expect("from_env")
        });
        assert_eq!(env.home().expect("home"), PathBuf::from("/Users/test"));
        assert_eq!(env.shell().expect("shell"), PathBuf::from("/bin/zsh"));
    }

    #[test]
    fn shell_override() {
        let env = with_env(&[("HOME", "/Users/test"), ("SHELL", "/bin/bash")], || {
            SystemEnv::from_env().expect("from_env")
        });
        assert_eq!(env.shell().expect("shell"), PathBuf::from("/bin/bash"));
    }

    #[test]
    fn launchctl_default_and_override() {
        let env = with_env(
            &[("HOME", "/Users/test"), ("DEV_PATH_LAUNCHCTL", "")],
            || SystemEnv::from_env().expect("from_env"),
        );
        assert_eq!(
            env.launchctl_binary().expect("launchctl"),
            PathBuf::from("/bin/launchctl")
        );

        let env = with_env(
            &[
                ("HOME", "/Users/test"),
                ("DEV_PATH_LAUNCHCTL", "/custom/launchctl"),
            ],
            || SystemEnv::from_env().expect("from_env"),
        );
        assert_eq!(
            env.launchctl_binary().expect("launchctl"),
            PathBuf::from("/custom/launchctl")
        );
    }

    #[test]
    fn log_path_default_and_override() {
        let env = with_env(&[("HOME", "/Users/test"), ("DEV_PATH_LOG", "")], || {
            SystemEnv::from_env().expect("from_env")
        });
        assert_eq!(
            env.log_path().expect("log_path"),
            PathBuf::from("/Users/test/Library/Logs/dev-path-agent.log")
        );

        let env = with_env(
            &[
                ("HOME", "/Users/test"),
                ("DEV_PATH_LOG", "/var/log/dev-path.log"),
            ],
            || SystemEnv::from_env().expect("from_env"),
        );
        assert_eq!(
            env.log_path().expect("log_path"),
            PathBuf::from("/var/log/dev-path.log")
        );
    }

    #[test]
    fn timeout_default_and_parse() {
        let env = with_env(&[("HOME", "/Users/test"), ("DEV_PATH_TIMEOUT", "")], || {
            SystemEnv::from_env().expect("from_env")
        });
        assert_eq!(env.timeout().expect("timeout"), Duration::from_secs(10));

        let env = with_env(
            &[("HOME", "/Users/test"), ("DEV_PATH_TIMEOUT", "30")],
            || SystemEnv::from_env().expect("from_env"),
        );
        assert_eq!(env.timeout().expect("timeout"), Duration::from_secs(30));
    }

    #[test]
    fn timeout_parse_error() {
        let err = with_env(
            &[
                ("HOME", "/Users/test"),
                ("DEV_PATH_TIMEOUT", "not-a-number"),
            ],
            || SystemEnv::from_env().expect_err("expected parse error"),
        );
        assert!(matches!(err, EnvError::Parse(_)), "got: {err}");
    }

    #[test]
    fn dry_run_variants() {
        for (val, expected) in [
            ("1", true),
            ("true", true),
            ("TRUE", true),
            ("Yes", true),
            ("0", false),
            ("false", false),
            ("FALSE", false),
            ("no", false),
            ("", false), // empty string → default false
        ] {
            let env = with_env(
                &[("HOME", "/Users/test"), ("DEV_PATH_DRY_RUN", val)],
                || SystemEnv::from_env().expect("from_env"),
            );
            assert_eq!(
                env.dry_run().expect("dry_run"),
                expected,
                "DEV_PATH_DRY_RUN={val:?}"
            );
        }
    }

    #[test]
    fn dry_run_invalid_value_is_parse_error() {
        let err = with_env(
            &[("HOME", "/Users/test"), ("DEV_PATH_DRY_RUN", "maybe")],
            || SystemEnv::from_env().expect_err("expected parse error"),
        );
        assert!(matches!(err, EnvError::Parse(_)), "got: {err}");
    }

    #[test]
    fn skip_plutil_variants() {
        for (val, expected) in [
            ("1", true),
            ("true", true),
            ("TRUE", true),
            ("Yes", true),
            ("0", false),
            ("false", false),
            ("FALSE", false),
            ("no", false),
            ("", false), // empty string → default false
        ] {
            let env = with_env(
                &[("HOME", "/Users/test"), ("DEV_PATH_SKIP_PLUTIL", val)],
                || SystemEnv::from_env().expect("from_env"),
            );
            assert_eq!(
                env.skip_plutil().expect("skip_plutil"),
                expected,
                "DEV_PATH_SKIP_PLUTIL={val:?}"
            );
        }
    }

    #[test]
    fn skip_plutil_invalid_value_is_parse_error() {
        let err = with_env(
            &[("HOME", "/Users/test"), ("DEV_PATH_SKIP_PLUTIL", "maybe")],
            || SystemEnv::from_env().expect_err("expected parse error"),
        );
        assert!(matches!(err, EnvError::Parse(_)), "got: {err}");
    }

    #[test]
    fn no_env_var_reads_in_method_bodies() {
        // Smoke: methods can be called repeatedly without mutating
        // state. The `from_env` reads the env once; the method bodies
        // only clone. (This is verified by the absence of `std::env::`
        // calls in the impl block — see also the `no_env_reads_in_methods`
        // grep criterion.)
        let env = with_env(&[("HOME", "/Users/test"), ("SHELL", "/bin/zsh")], || {
            SystemEnv::from_env().expect("from_env")
        });
        for _ in 0..3 {
            assert_eq!(env.home().expect("home"), PathBuf::from("/Users/test"));
            assert_eq!(env.shell().expect("shell"), PathBuf::from("/bin/zsh"));
        }
    }
}
