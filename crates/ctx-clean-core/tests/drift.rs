//! Context drift fixtures: instruction files that no longer match the repo.

use std::fs;
use std::path::Path;

use ctx_clean_core::{Report, ScanOptions, scan};

fn write(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, content).unwrap();
}

fn drift(r: &Report) -> Vec<(String, String, Option<usize>, String)> {
    r.drift
        .iter()
        .map(|d| (d.rule.clone(), d.path.clone(), d.line, d.message.clone()))
        .collect()
}

fn has(r: &Report, rule: &str, path: &str, line: Option<usize>, message: &str) -> bool {
    r.drift
        .iter()
        .any(|d| d.rule == rule && d.path == path && d.line == line && d.message == message)
}

fn drifted_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "package.json",
        r#"{"name": "demo", "scripts": {"build": "vite build", "test": "vitest"}, "devDependencies": {"vite": "1", "vitest": "1"}}"#,
    );
    write(
        root,
        "Makefile",
        "lint:\n\techo lint\n.PHONY: lint\nVAR := 1\n",
    );
    write(root, ".gitignore", "dist/\n.env\n");
    write(root, "src/main.ts", "console.log(1)\n");
    write(root, "docs/guide.md", "# Guide\n");
    write(
        root,
        "CLAUDE.md",
        "\
# Project rules
Entry point is `src/main.ts`; the old API lives in `src/api/legacy.ts`.
Read [the guide](docs/guide.md) and [setup](docs/setup.md#install).
Build output goes to `dist/app.js` and secrets to `.env`.
Tests use Jest and Vitest.
Run `npm run build` and `npm run test:e2e`, then `make lint` and `make deploy`.
See @docs/guide.md and @docs/missing.md for more.

```sh
npm run typecheck
```

```text
example output: `npm run imaginary` is not checked here
```
",
    );
    dir
}

#[test]
fn reports_dead_paths_and_imports() {
    let dir = drifted_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    assert!(
        has(
            &r,
            "drift.dead_path",
            "CLAUDE.md",
            Some(2),
            "Path does not exist: src/api/legacy.ts"
        ),
        "{:#?}",
        drift(&r)
    );
    assert!(has(
        &r,
        "drift.dead_path",
        "CLAUDE.md",
        Some(3),
        "Path does not exist: docs/setup.md"
    ));
    assert!(has(
        &r,
        "drift.dead_import",
        "CLAUDE.md",
        Some(7),
        "Imported file does not exist: @docs/missing.md"
    ));
    // Existing files, and gitignored generated paths, are not reported.
    let dead: Vec<_> = r
        .drift
        .iter()
        .filter(|d| d.rule == "drift.dead_path")
        .collect();
    assert_eq!(dead.len(), 2, "{dead:#?}");
}

#[test]
fn reports_stale_commands() {
    let dir = drifted_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    let stale: Vec<_> = r
        .drift
        .iter()
        .filter(|d| d.rule == "drift.stale_command")
        .map(|d| (d.line, d.message.as_str()))
        .collect();
    assert_eq!(
        stale,
        [
            (
                Some(6),
                "`npm run test:e2e`: no package.json defines a \"test:e2e\" script"
            ),
            (
                Some(6),
                "`make deploy`: no Makefile defines a \"deploy\" target"
            ),
            (
                Some(10),
                "`npm run typecheck`: no package.json defines a \"typecheck\" script"
            ),
        ]
    );
}

#[test]
fn reports_stale_stack_claims() {
    let dir = drifted_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    let stack: Vec<_> = r
        .drift
        .iter()
        .filter(|d| d.rule == "drift.stale_stack")
        .map(|d| d.message.as_str())
        .collect();
    // Vitest is declared; Jest is not.
    assert_eq!(stack, ["Mentions Jest, but no manifest declares jest"]);
}

#[test]
fn claude_imports_are_always_loaded() {
    let dir = drifted_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    let guide = r.files.iter().find(|f| f.path == "docs/guide.md").unwrap();
    assert!(guide.always_loaded);
    assert_eq!(r.totals.always_loaded_tokens, {
        let claude = r.files.iter().find(|f| f.path == "CLAUDE.md").unwrap();
        claude.tokens + guide.tokens
    });
}

#[test]
fn reports_duplicated_and_drifted_instruction_files() {
    let dir = tempfile::tempdir().unwrap();
    let shared = "\
- Always run the full test suite before committing changes.
- Never edit generated files under the build directory.
- Prefer small, focused pull requests with clear descriptions.
";
    write(dir.path(), "CLAUDE.md", shared);
    write(
        dir.path(),
        "AGENTS.md",
        &format!("{shared}- Use conventional commit messages for every commit.\n"),
    );
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    assert!(
        has(
            &r,
            "drift.duplicate_instructions",
            "AGENTS.md",
            None,
            "Shares 3 lines (~44 tokens) with CLAUDE.md; 1 line only here and 0 lines only in CLAUDE.md, so the copies have drifted"
        ),
        "{:#?}",
        drift(&r)
    );
}

#[test]
fn identical_instruction_files_suggest_claude_import_only_when_possible() {
    let dir = tempfile::tempdir().unwrap();
    let shared = "\
- Always run the full test suite before committing changes.
- Never edit generated files under the build directory.
- Prefer small, focused pull requests with clear descriptions.
";
    for name in ["AGENTS.md", "CLAUDE.md", ".cursorrules"] {
        write(dir.path(), name, shared);
    }
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    let msgs: Vec<_> = r
        .drift
        .iter()
        .filter(|d| d.rule == "drift.duplicate_instructions")
        .map(|d| (d.path.as_str(), d.message.as_str()))
        .collect();
    assert_eq!(
        msgs,
        [
            (
                ".cursorrules",
                "Same instructions as AGENTS.md (3 lines, ~44 tokens): keep one source of truth"
            ),
            (
                ".cursorrules",
                "Same instructions as CLAUDE.md (3 lines, ~44 tokens): keep one source of truth, e.g. make CLAUDE.md just @.cursorrules"
            ),
            (
                "AGENTS.md",
                "Same instructions as CLAUDE.md (3 lines, ~44 tokens): keep one source of truth, e.g. make CLAUDE.md just @AGENTS.md"
            ),
        ]
    );
}

#[test]
fn reports_always_loaded_budget() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "CLAUDE.md",
        &"Follow the rules carefully.\n".repeat(800),
    );
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    let budget: Vec<_> = r
        .drift
        .iter()
        .filter(|d| d.rule == "drift.always_loaded_budget")
        .collect();
    assert_eq!(budget.len(), 1);
    assert_eq!(budget[0].path, "CLAUDE.md");
    assert!(
        budget[0]
            .message
            .starts_with("Always-loaded instructions total ~5,600 tokens")
    );
}

#[test]
fn no_manifest_means_no_stack_check() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "AGENTS.md", "We test with pytest.\n");
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    assert!(r.drift.is_empty(), "{:#?}", drift(&r));
}
