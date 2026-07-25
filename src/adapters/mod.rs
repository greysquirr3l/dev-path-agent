// src/adapters/mod.rs — concrete impls of the port traits. This is the
// only module that shells out to system binaries.

pub mod homebrew;
pub mod login_capture;
pub mod system_env;
pub mod system_launchctl;
pub mod system_plist;
