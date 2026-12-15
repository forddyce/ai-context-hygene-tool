> This is an independent open-source project and is not affiliated with, endorsed by, sponsored by, or maintained by Anthropic or other AI companies. Any AI agents are referenced only to describe the tools this project supports.
>
> This project has **no affiliated cryptocurrency, token, or paid sponsorship program**. Anything claiming otherwise is unauthorized and should be treated as a scam. The only way to support the project is by contributing on GitHub.

# ctx-clean

**Find AI slop in your repo: token-heavy noise, stale docs, and context drift.**

> **Status: early development (pre-alpha).** `ctx-clean scan` (token report), `ctx-clean check` (noise scoring with receipts, plus context drift), `ctx-clean ui` (local web dashboard), `ctx-clean tui` (terminal interface), and `ctx-clean ignore|archive|trash|restore` (reversible cleanup) work. First release pending.

![ctx-clean treemap: tiles sized by tokens, colored by noise tier](docs/screenshots/treemap.png)

## Preview

`ctx-clean ui` opens a local dashboard in your browser.

### Overview

Total and always-loaded tokens, tier counts, tokens by kind, and the biggest directories and files.

![Overview: total tokens, always-loaded tokens, tiers, tokens by kind](docs/screenshots/overview.png)

### Findings with scoring receipts

Every flagged file, with the exact rules that fired and their points.

![Findings: flagged files with their scoring receipts](docs/screenshots/findings.png)

### Context drift

Instruction files that no longer match the repo, with links to the exact line.

![Context drift: dead paths, stale commands, stale stack claims, dead imports](docs/screenshots/drift.png)

### File detail

Metadata, receipt, drift findings, and a preview with the flagged line highlighted.

![File detail: metadata, receipt, drift findings, preview with the line highlighted](docs/screenshots/file.png)

### Terminal UI: findings and receipts

`ctx-clean tui` brings findings, scoring receipts, drift, and safe actions to your terminal, including over SSH. These terminal captures use a synthetic demo repository, not private project contents.

![Terminal UI: flagged files with a scoring receipt and token totals](docs/screenshots/tui-findings.png)

### Terminal UI: cleanup preview

Review the selected paths and proposed changes before explicitly confirming an action. This archive preview was cancelled; no files were moved.

![Terminal UI: archive preview showing the target path and proposed ignore changes before confirmation](docs/screenshots/tui-action-preview.png)

### Terminal UI: context drift

Browse dead paths, stale commands, and outdated stack claims with the affected file and line number.

![Terminal UI: context drift findings with the selected missing path explained](docs/screenshots/tui-drift.png)

## Why

AI-assisted development (Cursor, Claude Code, Codex, Aider, …) leaves sprawl behind: orphaned scripts, outdated plans and specs, scratch files, backups, and instruction files that no longer match the code.

Disk cleaners measure **bytes**. `ctx-clean` measures **tokens**. A 20 KB outdated spec won't show up in a disk cleaner, but it costs an agent thousands of tokens every time it's read and can steer it toward outdated patterns.

Core principles:

- **Tokens, not bytes.** Especially *always-loaded* tokens: agent instruction files like `CLAUDE.md` and `AGENTS.md` are paid on every turn.
- **Deterministic and local.** No LLM calls, no network, no data leaves your machine.
- **Transparent receipts.** Every finding explains exactly why it was flagged.
- **Reversible.** Ignore, archive, or move to trash. Never hard-delete.

## Privacy and safety

`ctx-clean` is a local tool and is designed so that **nothing about your repo leaves your machine**:

- **No network calls.** The binary contains no HTTP client — there is no telemetry, no analytics, no update check, no LLM/API calls, and no upload of file names or contents. The only time it touches the network stack at all is the `ctx-clean ui` web server, which listens on `127.0.0.1` (your own machine) only.
- **`scan` and `check` are read-only.** They never modify, move, or delete a file. The scanner reads file contents locally for two purposes only: estimating tokens and searching for file-name references. Secrets files like `.env` are additionally *protected* — they can never be flagged for cleanup.
- **Only two external commands are run:** `git ls-files` and `git log` (read-only, to learn which files are tracked and when they last changed). No git command writes anything.
- **Cleanup actions are opt-in and reversible.** Nothing is removed unless you explicitly run an action, every action supports `--dry-run`, and ignore/archive/trash operations are recorded in `.ctx-clean/manifest.json` so they can be undone with `ctx-clean restore`. There is no hard-delete action.
- **Credentials are never a target.** `ctx-clean` does not look for, collect, or transmit secrets, keys, tokens, or credentials. Files that typically contain them (`.env*`, manifests, lockfiles, CI configs) are on the protected list.
- **The web UI can't be reached by other machines or websites.** The server binds to `127.0.0.1`, requires a random per-session token exchanged for an `HttpOnly` cookie, rejects unexpected `Host`/`Origin` headers (DNS-rebinding and CSRF defenses), and only serves file previews for paths already in the report. See [`ctx-clean ui`](#ctx-clean-ui-path) for details.
- **Dependencies are vetted.** Only releases at least 7 days old are used (see `AGENTS.md`), and `cargo audit`/`npm audit` run clean.

You can verify the no-network claim yourself: run `ctx-clean scan` or `check` with your network disabled — everything works the same.

## Install

Prebuilt binaries for Linux, macOS, and Windows will be published on [GitHub Releases](https://github.com/forddyce/ai-context-hygene-tool/releases) with shell and PowerShell installers *(planned, first release pending)*.

With a Rust toolchain installed, you will also be able to run `cargo install ctx-clean` *(planned)*.

## Build and run from source

### Prerequisites

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) and npm (only needed to build the web UI)

### Steps

```sh
git clone https://github.com/forddyce/ai-context-hygene-tool.git
cd ai-context-hygene-tool

# 1. Build the web UI (output goes to crates/ctx-clean/web-dist)
cd web
npm ci
npm run build
cd ..

# 2. Build the CLI and scan a repo
cargo build --release
./target/release/ctx-clean scan /path/to/your/repo

# 3. Open the web UI
./target/release/ctx-clean ui /path/to/your/repo

# Or run without a release build
cargo run -p ctx-clean -- scan /path/to/your/repo
```

`git` is optional: without it (or outside a git repo) the scan still works, just without git metadata.

The web UI is embedded into the binary at build time, so rebuild the CLI after `npm run build`. If you skip step 1, everything else still works and `ctx-clean ui` shows a page explaining how to build the UI.

### Working on the web UI

For hot reload, run the server and the Vite dev server side by side:

```sh
cargo run -p ctx-clean -- ui /path/to/your/repo --port 7878 --no-open
cd web && npm run dev
```

Then open `http://localhost:5173/api/session?t=<token>`, using the token from the URL the first command printed. Vite proxies `/api` to the Rust server (set `CTX_CLEAN_API` to use another address).

### Run the checks

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test

cd web && npm run check
```

## Usage

### `ctx-clean scan [PATH]`

Token report for a directory (default: current directory).

| Option | Description |
|---|---|
| `--include-ignored` | Also scan files excluded by `.gitignore` (build output, caches, ...) |
| `--json` | Print the full report as JSON (all files, kinds, git metadata) |
| `--top N` | Number of top files and directories to list (default 10) |

Example (shortened):

```text
ctx-clean scan · /home/me/projects/stock
Token estimator: chars/4

  Total          115 files     ~3,058,993 tokens  (11.7 MB)
  Always-loaded  1 file        ~466 tokens  (paid on every agent session)
  Git            not a git repository
  Skipped        240 binary, 0 unreadable

By kind
  data                    71 files    ~3,006,931 tokens   98.3%
  code                    19 files       ~27,506 tokens    0.9%
  docs                    16 files       ~17,436 tokens    0.6%

Top 10 files by tokens
      ~214,697  data                data/backtests/20261021_151401/technical_3d_trades.csv
      ...

Always-loaded files
          ~466  AGENTS.md
```

Tokens default to the fast `characters / 4` estimate (rounded up). Set `"tokenizer": "cl100k_base"` in `.ctxcleanrc.json` for local BPE counts using the bundled `tiktoken-rs` vocabulary. No model download, credentials, or network request is needed. This mode is slower, treats special-token-looking text as ordinary repository text, and counts against this specific vocabulary—not necessarily your agent's model tokenizer or full prompt overhead. Invalid UTF-8 is decoded with replacement characters, as in the default mode. Files larger than 10 MiB retain the bounded-read `bytes / 4` estimate; when present, this fallback is named in the report's `token_estimator` field and the CLI summary. Both modes feed the same CLI/web/TUI totals, scoring thresholds, and always-loaded budget checks.

*Always-loaded* files are agent instruction files loaded at the start of every session: root `CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, `.cursorrules`, `.windsurfrules`, `.clinerules`, `.github/copilot-instructions.md`, and Cursor/Windsurf rules marked always-apply.

### `ctx-clean check [PATH]`

Scores every file for noise and prints the flagged ones with a **scoring receipt** explaining exactly why.

| Option | Description |
|---|---|
| `--include-ignored` | Also scan files excluded by `.gitignore` |
| `--json` | Print the full report as JSON (every file's score, tier, and receipt) |
| `--fail-on safe\|review\|drift\|deps` | Exit with code 1 if any file reaches that tier, or (`drift`/`deps`) if there are drift or dependency findings. Can be repeated. |

Example:

```text
docs/architecture_v1_old.md  |  ~4,820 tokens  |  Score: 90 [SAFE TO CLEAN]
  ├─ +40  Unreferenced (no other file mentions architecture_v1_old.md)  noise.orphan.doc
  ├─ +30  Matches noise naming pattern (*_old.*)                        noise.name.strong
  └─ +20  Stale (untouched for 94 days / 37 commits)                    noise.stale
```

Files are grouped into tiers by score (0–100):

- **Safe to clean (70–100):** high-confidence noise. It always takes at least two independent signals.
- **Review first (40–69):** likely stale or unreferenced; needs a human look.
- **Healthy (0–39):** not reported.

#### Scoring rules

| Rule | Points | When |
|---|---|---|
| `noise.orphan.doc` | +40 | A doc file whose name no other file mentions |
| `noise.orphan.code` | +30 | A code file that nothing imports or mentions (entrypoints like `main.*`, `index.*`, `*.config.*`, `scripts/` are excluded) |
| `noise.name.strong` | +30 | `*_old.*`, `*_backup.*`, `*.bak`, `*.orig`, `*_copy.*`, `scratch*`, `temp_*`, `tmp_*`, `*_deprecated.*` |
| `noise.name.weak` | +20 | Agent scratch docs (`plan*`, `notes*`, `session*`, `prompt*`, `handoff*`, `progress*`), `*_draft.*`, `*_v2`, `debug_*`, `test_*` outside test folders |
| `noise.name.custom` | +30 | Matches a configured `noise_patterns` pattern (shares the naming category; never stacks with built-in naming rules) |
| `noise.git.untracked_root` | +20 | Untracked file in the repo root or `docs/` |
| `noise.git.untracked` | +10 | Untracked file elsewhere |
| `noise.stale.strong` | +30 | Untouched for > 180 days and ≥ 50 commits since |
| `noise.stale` | +20 | Untouched for > 60 days and ≥ 20 commits since |
| `noise.duplicate` | +30 | Byte-identical copy of another file |
| `noise.bulk.data` | +15 | Data/log/JSON file ≥ 5,000 tokens |
| `value.referenced_by_instructions` | −30 | Mentioned in an agent instruction file or README |
| `value.recently_modified` | −20 | Changed in the last 14 days or last 10 commits |

Only the strongest rule per category counts. Some files are **never flagged**: agent instruction files, manifests and lockfiles, `.env*`, README/LICENSE/CHANGELOG, CI and migrations, `.github/`/`.claude/`/`.cursor/` folders, and build output.

#### Context drift

`check` also reports instruction files that no longer match the repo. These findings are advisory and point at the exact line:

```text
CLAUDE.md:2  Path does not exist: src/api/legacy.ts
  └─ drift.dead_path
CLAUDE.md:6  `npm run test:e2e`: no package.json defines a "test:e2e" script
  └─ drift.stale_command
```

| Rule | What it catches |
|---|---|
| `drift.dead_path` | A path in an instruction file (inline code or a markdown link) that doesn't exist. Gitignored paths like `dist/` or `.env` are skipped. |
| `drift.dead_import` | A `CLAUDE.md` `@import` pointing at a missing file |
| `drift.stale_command` | `npm/pnpm/yarn/bun run <script>`, `make <target>`, or `just <recipe>` in an instruction file or README that isn't defined anywhere |
| `drift.stale_stack` | A tool named in an instruction file (Jest, Prisma, pytest, Tokio, ...) that no manifest declares |
| `drift.duplicate_instructions` | Two instruction files (e.g. `CLAUDE.md` and `AGENTS.md`) repeating the same lines, which drift apart over time. Tip: make `CLAUDE.md` just `@AGENTS.md`. |
| `drift.always_loaded_budget` | Always-loaded instructions over ~5,000 tokens |

Files imported from `CLAUDE.md` with `@path` count as always-loaded too.

#### Dependency hygiene

`check` also cross-references the dependencies declared in your manifests with what your code actually imports — fully offline, against the repo's own files:

```text
totally-undeclared  imported by 1 file(s) but not declared in any package.json
  └─ deps.undeclared
dayjs  declared in package.json but no JS/TS file imports it
  └─ deps.unused
```

| Rule | What it catches |
|---|---|
| `deps.undeclared` | A package imported in JS/TS or Python code that no manifest declares — a common AI hallucination symptom that breaks at install/runtime |
| `deps.unused` | A dependency declared in `package.json`, `pyproject.toml`, or `requirements*.txt` that nothing imports |

Supported ecosystems: JS/TS (`package.json`, including `devDependencies` and workspace package names) and Python (`pyproject.toml`, `requirements*.txt`, with a dist-name → module-name mapping for cases like `scikit-learn` → `sklearn` and `python-dotenv` → `dotenv`). Node built-ins, Python stdlib, relative imports, and local modules are ignored. `@types/*` packages count as used when their runtime package is imported.

These findings are **advisory only**: config-driven plugins, peer packages, and tools invoked via scripts may be listed even though they are in use. The same import graph also improves `noise.orphan.*` detection — a file imported by another file is never flagged as orphaned.

### `ctx-clean ui [PATH]`

Starts a local web server and opens the dashboard in your browser: overview, a token treemap (tiles sized by tokens, colored by noise tier), findings with receipts, dependency hygiene, context drift, and file details with a preview, and a History view for undoing actions. Select findings to ignore, archive, or trash them; every action asks for confirmation and the server rescans automatically afterwards. A manual **Rescan** button is also available.

| Option | Description |
|---|---|
| `--include-ignored` | Also scan files excluded by `.gitignore` |
| `--port N` | Port to listen on (default: a random free port) |
| `--no-open` | Print the link instead of opening a browser (e.g. over SSH, then forward the port) |

The server is built to be safe on a shared machine:

- It listens on `127.0.0.1` only, never on your network.
- The printed link contains a random one-time token that is exchanged for an `HttpOnly`, `SameSite=Strict` session cookie. Without it, the API refuses every request.
- Requests with an unexpected `Host` header (DNS rebinding) or a cross-site `Origin` are rejected. Only `POST` requests can change anything.
- File previews are limited to files in the current report: no path traversal, no ignored files. Action paths are validated to stay inside the repo.
- Every action shows the exact change list before applying; nothing happens from a single click.
- Press `Ctrl+C` to stop it; the token dies with the process.

### `ctx-clean ignore|archive|trash <paths...>`

The cleanup actions, ordered from mildest to strongest. All support `--dry-run` (prints the exact change list, touches nothing), ask for confirmation in a terminal (`--yes` skips), and are recorded in `.ctx-clean/manifest.json` so they can be undone.

```text
ctx-clean ignore plan.md scratch.py        # dry-run first: shows what would change
ctx-clean ignore notes.md --agent cursor,claude --claude-target local
ctx-clean ignore notes.md --agent windsurf --dry-run
ctx-clean archive docs/old-plan.md
ctx-clean trash dump.csv
ctx-clean restore --list                   # action history
ctx-clean restore m18eefed86023073c        # undo one entry
ctx-clean restore                          # undo everything not yet undone
```

| Action | What it does |
|---|---|
| `ignore` | Adds each path to every *detected* agent's supported exclusion mechanism. Files stay on disk; the effect depends on the agent/tool (indexing exclusions are not access controls). |
| `archive` | Moves files into `.ctx-archive/` (auto-added to `.gitignore`). |
| `trash` | Moves files to the OS trash (never a hard delete). |

**Ignore targets** (auto-detected from files like `.cursor/`, `CLAUDE.md`, `.gemini/`; override with `--agent`):

| Agent | Mechanism written |
|---|---|
| Cursor | `.cursorignore` (gitignore syntax) |
| Aider | `.aiderignore` |
| JetBrains AI | `.aiignore` |
| Gemini CLI | `.geminiignore` |
| Claude Code | `permissions.deny` `Read(...)` rules — Claude has **no** `.claudeignore`. `--claude-target local` (default) writes the personal `.claude/settings.local.json`; `shared` writes `.claude/settings.json`. |
| Windsurf | `.codeiumignore` (gitignore syntax); detected from `.windsurf/`, `.windsurfrules`, or an existing `.codeiumignore`. Select explicitly with `--agent windsurf`. |

**Verified scope (2026-12-15):** [Windsurf Cascade's documentation](https://docs.devin.ai/windsurf/plugins/cascade/cascade-overview) documents `.codeiumignore`. [Current Devin Desktop documentation](https://docs.devin.ai/desktop/context-awareness/devin-ignore) also recognizes this legacy filename for indexing, Tab, and DeepWiki, but explicitly says it does **not** block Devin Local's file tools. `ctx-clean` does not create `.windsurfignore`. `--agent all` includes Windsurf.

**Codex:** no dedicated context-ignore writer was verified in the official configuration documentation, so `--agent codex` is intentionally unsupported. Codex's [filesystem-deny profiles](https://learn.chatgpt.com/docs/config-file/config-sample.md) are sandbox policy, not an equivalent ignore file; `ctx-clean` does not modify them or invent `.codexignore` rules. Scanning, checking, archive, and trash still work on repositories using Codex.

Restore removes exactly the lines/rules each action added, moves archives back, and restores trash entries via the OS trash on Linux and Windows (on macOS, restore from Trash manually). `.ctx-clean/` and `.ctx-archive/` are never scanned.

### `ctx-clean tui [PATH]`

Opens a keyboard-driven terminal interface, including over SSH. Requires an interactive terminal for both input and output; use `scan`/`check` for pipes or CI. Supports `--include-ignored` and needs no browser or Node.js.

The header shows total and always-loaded tokens. **Findings** lists flagged files, **Files** includes all scanned files, **Deps** lists dependency hygiene findings, **Drift** explains stale instructions, and **History** lists cleanup actions, newest first. The details pane shows the selected file's scoring receipt or the selected dep/drift/history entry.

| Key | Action |
|---|---|
| `Tab` | Cycle Findings, Files, Deps, Drift, History |
| `↑`/`↓` or `k`/`j` | Navigate entries |
| `PageUp` / `PageDown` | Scroll details (or the action preview) |
| `Space` | Toggle file selection; protected files cannot be selected |
| `i` / `a` / `t` | Preview ignore / archive / trash for selected files |
| `c` | Toggle Claude local/shared settings target (default: local) |
| `u` | Preview restoring the highlighted History entry |
| `y` | Apply only while a preview is open; Enter does not confirm |
| `n` / `Esc` | Cancel an open preview without changes |
| `r` | Rescan manually and clear selections |
| `q` / `Ctrl+C` | Quit (`q` cancels an open preview first) |

Selections persist between views. Ignore uses auto-detected agents; choose specific agents with the CLI's `--agent` option. Cleanup previews show proposed changes and warnings; restore confirmations list the recorded affected paths. Actions reuse the same core safety checks as the CLI/web UI and rescan afterwards, including after errors to reflect any partial changes. No background watching or automatic cleanup occurs. On macOS, restoring trashed files may require the OS Trash interface.

## Why this tech stack

- **Rust, single binary.** Anyone can download one file and run it in their repo; no Node, Python, or other runtime needed. Rust is also fast enough to scan large monorepos interactively.
- **The `ignore` crate** (from ripgrep) walks the repo in parallel and respects `.gitignore` exactly the way developers expect.
- **The `git` CLI instead of a git library.** One `git ls-files` and one `git log` call give all the history data in a single pass, with no libgit2/OpenSSL to link. That keeps cross-platform builds simple, and the scan still works when git isn't installed.
- **Library + binary workspace.** All analysis lives in `ctx-clean-core`; the CLI, web UI, and TUI only render the same versioned JSON report, so they can't disagree.
- **Local web UI embedded in the binary (Svelte 5 + Vite, served by `axum`).** A browser gives the best bird's-eye view (e.g. a token treemap, laid out with `d3-hierarchy`). The built UI (~30 KB gzipped JS) is embedded with `rust-embed`, so it's still a single download. Svelte was chosen for its small bundle size. The UI is dark-only to keep it simple.
- **A terminal UI as well (ratatui),** for SSH and headless machines where a browser isn't available.
- **Local-only server with real safeguards.** Because the UI can move files, the server binds to `127.0.0.1` only, requires a random per-session token, checks `Host`/`Origin` headers, and sends a strict Content Security Policy. Session cookies are named per port, so two `ctx-clean ui` sessions don't log each other out.
- **Per-agent ignore writers.** There is no universal "AI ignore" file. Cursor, Aider, JetBrains AI, Gemini CLI, and Windsurf use their own ignore files, and Claude Code has **no** `.claudeignore`: it uses `permissions.deny` `Read(...)` rules in `.claude/settings.json`. `ctx-clean` writes the right format for each agent it detects (for Claude, it asks and defaults to the personal `.claude/settings.local.json`).
- **Deterministic scoring with conservative weights.** No single signal can mark a file "Safe to Clean"; it always takes at least two independent signals. Every rule has a stable ID shown in the receipt, and all weights live in one table (`crates/ctx-clean-core/src/rules.rs`).
- **Language-agnostic reference search.** Instead of a parser per language, one Aho–Corasick pass looks for each file's name and common import spellings (`./stem`, `dir/stem`, `dir.stem`, `mod stem`, `import stem`). It's fast, works for any language, and errs on the side of "referenced" (safe direction).
- **Manual rescan.** No file watcher: simpler and predictable. The UI rescans after each action.
- **Dual MIT / Apache-2.0 license,** the Rust ecosystem convention.

## Repository configuration

Place an optional `.ctxcleanrc.json` in the directory you scan. CLI, web, and TUI share this configuration; rescanning reloads it. Invalid JSON, unknown fields, and invalid thresholds stop the operation rather than silently falling back.

```json
{
  "tokenizer": "chars",
  "review_threshold": 40,
  "safe_threshold": 70,
  "protected_patterns": ["handwritten-notes/**"],
  "noise_patterns": ["generated-notes/", "*_scratchpad.*"],
  "dependency_allowlist": ["runtime-plugin"],
  "drift_allowlist": [],
  "agents": ["cursor", "claude"]
}
```

- `tokenizer` accepts `"chars"` (default, no BPE initialization) or `"cl100k_base"` (opt-in local BPE counts). Rescan after changing it. The vocabulary ships in the binary; no extra runtime or download is required.
- Thresholds may only be raised: `40 <= review_threshold < safe_threshold <= 100`, with `safe_threshold >= 70`. Scores and scoring receipts remain unchanged.
- `protected_patterns` uses additive gitignore-style patterns relative to the scan root (no `!` negation). Matching files stay in token reports but cannot be cleanup targets. Built-in protections remain in force. When any custom protection patterns exist, directory-wide actions are rejected to prevent moving protected descendants; select individual files instead. The config file itself is protected.
- `noise_patterns` adds gitignore-style noise hints, relative to the scan root. Each matching file gets at most one `noise.name.custom` signal (+30), with the first matching pattern in its receipt. It shares the naming category with built-in naming rules, so overlapping patterns and built-in names do not stack; built-in rules win equal-point ties. The hint alone cannot reach Safe to Clean, and built-in/custom protections still take precedence. Patterns must be nonempty single lines, without `!` negation or `#` comments. Omit this field or use `[]` to retain the default behavior. This does not exclude files or automatically clean them.
- `dependency_allowlist` suppresses dependency findings for exact package names. `drift_allowlist` suppresses exact drift rule IDs. Neither changes noise scores.
- `agents` sets default ignore targets; omit it for auto-detection or use `[]` to disable default writers. Explicit CLI `--agent` choices take precedence. Supported names: `cursor`, `aider`, `jet_brains`, `gemini`, `claude`, `windsurf`.

## Limitations

- Agent ignore files and deny rules are **context-hygiene tools, not security boundaries**: agents can still read files through shell commands.
- Heuristics can misfire. That's why findings are split into **Safe to Clean** (multiple signals) and **Review First**, and every action is reversible.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.
