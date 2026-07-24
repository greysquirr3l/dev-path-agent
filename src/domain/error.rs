// src/domain/error.rs — DomainError (T05 fills this in).
#![allow(dead_code)]

/// Marker so T01 compiles. T05 replaces with the real enum.
#[derive(Debug, thiserror::Error)]
#[error("domain error placeholder")]
pub struct DomainError;
