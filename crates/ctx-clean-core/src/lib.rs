//! Analysis engine for `ctx-clean`.
//!
//! All analysis and actions live here; front-ends (CLI, web UI, TUI) only render
//! the serializable report this crate produces.

pub mod classify;
pub mod git;
pub mod model;
pub mod scan;

pub use model::{FileKind, FileRecord, Report};
pub use scan::{ScanOptions, scan};

/// Version of the engine crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Version of the JSON report schema shared by all front-ends.
pub const SCHEMA_VERSION: u32 = 1;
