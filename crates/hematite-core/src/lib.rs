//! Core types, diagnostics and shared helpers for Hematite.
//!
//! This crate holds no platform-specific I/O beyond readiness probes. Keep it
//! dependency-light so the rest of the workspace can build on it quickly.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod doctor;

pub use doctor::{Check, Report, Status};

/// Crate version, taken from the package manifest at compile time.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
