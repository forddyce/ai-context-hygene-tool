//! Analysis engine for `ctx-clean`.
//!
//! All analysis and actions live here; front-ends (CLI, web UI, TUI) only render
//! the serializable report this crate produces.

/// Version of the engine crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Version of the JSON report schema shared by all front-ends.
pub const SCHEMA_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert!(!VERSION.is_empty());
    }
}
