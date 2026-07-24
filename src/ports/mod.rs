// src/ports/mod.rs — consumer-owned port traits. Concrete adapters live
// in src/adapters/. The recording mocks (`MockLaunchctl`, `MockPlist`,
// `MockEnv`) live in the same modules, gated by `#[cfg(any(test,
// feature = "test"))]` so unit tests and integration tests can
// share them.

pub mod env;
pub mod launchctl;
pub mod plist;

pub use env::{Env, EnvError};
pub use launchctl::{Launchctl, LaunchctlError};
pub use plist::{Plist, PlistDoc, PlistError};
