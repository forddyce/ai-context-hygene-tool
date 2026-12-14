# AGENTS.md

Project: `ctx-clean`, a Rust CLI (+ embedded Svelte web UI) that analyzes repos for AI context noise.

## Layout
- `crates/ctx-clean-core`: library, all analysis/actions (`actions.rs` = plan/apply/restore + `.ctx-clean/manifest.json`).
- `crates/ctx-clean`: binary (CLI, web server, ratatui TUI in `crates/ctx-clean/src/tui.rs`).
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
- Dependencies: only use releases ≥ 7 days old. npm: exact pins, install with `npm install --min-release-age=7`. Rust: add to `[workspace.dependencies]` in the root `Cargo.toml`. Whenever `Cargo.lock` changes, check every registry crate's publish date (crates.io API `/api/v1/crates/<name>/<version>`, `created_at`) and use `cargo update -p <name>@<ver> --precise <older>` for anything too new, transitive crates included.
- Git metadata comes from the `git` CLI (`crates/ctx-clean-core/src/git.rs`), not a git library.
- Web UI: release builds embed `crates/ctx-clean/web-dist` at compile time, so run `npm run build` in `web/` **before** `cargo build --release`. Debug builds read the folder at runtime. The UI is dark-only.
- `ctx-clean ui` runs until stopped: start it in the background and read its output with a short timeout (it prints the session link right away).
- `ctx-clean tui` requires interactive stdin/stdout; smoke-test with a PTY, then quit with `q` or Ctrl+C. Headless TUI rendering/state tests run in `cargo test`. Hold `unicode-segmentation` at 1.13.3 until 1.14.0 meets the dependency age rule (published 2026-12-08).
- Exception to the 7-day rule: `pin-project-lite` 0.2.19 (every older 0.2.x since 0.2.7 is yanked for a soundness bug).
- CI exists now (`.github/workflows/ci.yml` + cargo-dist `release.yml`); still run all checks locally before committing. Release workflow is generated — edit `dist-workspace.toml` and re-run `cargo dist generate`, don't hand-edit `release.yml`.
