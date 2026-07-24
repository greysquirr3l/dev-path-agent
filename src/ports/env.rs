// src/ports/env.rs — T08 declares the Env trait; T09 implements SystemEnv.
#![allow(dead_code)]

use std::path::PathBuf;
use std::time::Duration;

/// Placeholder Env trait. T08 replaces.
pub trait Env: Send + Sync {
    /// The user's home directory.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if `HOME` is unset.
    fn home(&self) -> Result<PathBuf, EnvError>;
    /// The user's login shell.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if `SHELL` is unset and no default
    /// applies.
    fn shell(&self) -> Result<PathBuf, EnvError>;
    /// The launchctl binary path.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if neither `DEV_PATH_LAUNCHCTL` nor the
    /// system default is resolvable.
    fn launchctl_binary(&self) -> Result<PathBuf, EnvError>;
    /// The run log path.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Missing` if `DEV_PATH_LOG` is unset and the
    /// default parent directory cannot be resolved.
    fn log_path(&self, default: &std::path::Path) -> Result<PathBuf, EnvError>;
    /// The shell-capture timeout.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Parse` if `DEV_PATH_TIMEOUT` is not an integer.
    fn timeout_secs(&self) -> Result<Duration, EnvError>;
    /// Whether the run is a dry run.
    ///
    /// # Errors
    ///
    /// Returns `EnvError::Parse` if `DEV_PATH_DRY_RUN` is not a recognised
    /// truthy/falsy value.
    fn dry_run(&self) -> Result<bool, EnvError>;
}

#[derive(Debug, thiserror::Error)]
pub enum EnvError {
    #[error("placeholder env error: {0}")]
    Placeholder(String),
}
