//! Analysis engine for `ctx-clean`.
//!
//! All analysis and actions live here; front-ends (CLI, web UI, TUI) only render
//! the serializable report this crate produces.

pub mod classify;
mod drift;
pub mod fmt;
pub mod git;
pub mod model;
mod noise;
pub mod rules;
pub mod scan;

pub use model::{DriftFinding, FileKind, FileRecord, Report, Tier};
pub use scan::{ScanOptions, scan};

/// Version of the engine crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Version of the JSON report schema shared by all front-ends.
pub const SCHEMA_VERSION: u32 = 1;
