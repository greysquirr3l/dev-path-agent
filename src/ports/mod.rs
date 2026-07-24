// src/ports/mod.rs — consumer-owned port traits. Concrete adapters live
// in src/adapters/. The mocks also live here, gated by #[cfg(test)] or
// the `test-support` feature so integration tests can use them.

#![allow(unused_imports)] // bridge: T01 placeholder traits are referenced by re-exports even before T08 fills them.

pub mod env;
pub mod launchctl;
pub mod plist;

pub use env::{Env, EnvError};
pub use launchctl::{Launchctl, LaunchctlError};
pub use plist::{Plist, PlistError};
