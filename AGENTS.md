# AGENTS.md

Project: `ctx-clean`, a Rust CLI (+ embedded Svelte web UI) that analyzes repos for AI context noise.

## Layout
- `crates/ctx-clean-core`: library, all analysis/actions.
- `crates/ctx-clean`: binary (CLI; later web server + TUI).
- `web/`: Svelte 5 + Vite + TS. Builds into `crates/ctx-clean/web-dist/` (gitignored).

## Setup
Rust may not be on PATH in non-login shells: run `source ~/.cargo/env` first.

## Verify (run all before considering work done)
```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cd web && npm run check && npm run build
```

## Conventions
- Dependencies: only use releases ≥ 7 days old. npm: exact pins, install with `npm install --min-release-age=7`. Rust: add to `[workspace.dependencies]` in the root `Cargo.toml`.
- No CI yet (planned for Phase 5); checks are run locally.
