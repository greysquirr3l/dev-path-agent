// src/ports/launchctl.rs — T08 declares the Launchctl trait + mock;
// T10 implements the concrete adapter.
#![allow(dead_code)]

use std::path::Path;

/// Placeholder trait. T08 replaces with the full consumer-owned port trait
/// and T10 implements it on `SystemLaunchctl` in `src/adapters/`.
pub trait Launchctl: Send + Sync {
    /// Set a launchd environment variable.
    ///
    /// # Errors
    ///
    /// Returns `LaunchctlError::Spawn` if the launchctl binary cannot be
    /// spawned, or `LaunchctlError::NonZeroExit` on a non-zero exit.
    fn setenv(&self, key: &str, value: &str) -> Result<(), LaunchctlError>;
    /// Unset a launchd environment variable.
    ///
    /// # Errors
    ///
    /// See `setenv`.
    fn unsetenv(&self, key: &str) -> Result<(), LaunchctlError>;
    /// Read a launchd environment variable.
    ///
    /// # Errors
    ///
    /// See `setenv`.
    fn getenv(&self, key: &str) -> Result<Option<String>, LaunchctlError>;
    /// Bootstrap a launchd agent.
    ///
    /// # Errors
    ///
    /// See `setenv`.
    fn bootstrap(&self, uid: u32, plist: &Path) -> Result<(), LaunchctlError>;
    /// Boot out a launchd agent.
    ///
    /// # Errors
    ///
    /// See `setenv`. Bootout of a not-loaded agent returns `NonZeroExit`;
    /// the caller decides whether to treat that as success.
    fn bootout(&self, uid: u32, label: &str) -> Result<(), LaunchctlError>;
    /// Kickstart a launchd agent.
    ///
    /// # Errors
    ///
    /// See `setenv`.
    fn kickstart(&self, uid: u32, label: &str) -> Result<(), LaunchctlError>;
    /// Print a launchd agent's state.
    ///
    /// # Errors
    ///
    /// See `setenv`. The returned string is the captured stdout.
    fn print_agent(&self, uid: u32, label: &str) -> Result<String, LaunchctlError>;
}

/// Placeholder error. T08 replaces with the full thiserror enum.
#[derive(Debug, thiserror::Error)]
pub enum LaunchctlError {
    #[error("placeholder launchctl error: {0}")]
    Placeholder(String),
}
