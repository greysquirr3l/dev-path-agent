// src/domain/mod.rs — pure domain logic. No std::process, no std::env,
// no I/O. Layered into separate modules per task.

pub mod error;
pub mod path;
pub mod tier;
