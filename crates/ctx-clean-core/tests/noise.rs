//! Fixture repos for the worked examples in plan §4.3 plus false-positive traps.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use ctx_clean_core::{FileRecord, Report, ScanOptions, Tier, scan};

const DAY: i64 = 86_400;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn write(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, content).unwrap();
}

fn git(root: &Path, args: &[&str], date: Option<i64>) {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args([
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
    ]);
    if let Some(t) = date {
        let d = format!("@{t} +0000");
        cmd.env("GIT_AUTHOR_DATE", &d).env("GIT_COMMITTER_DATE", &d);
    }
    assert!(cmd.args(args).status().unwrap().success(), "git {args:?}");
}

fn commit_all(root: &Path, msg: &str, date: i64) {
    git(root, &["add", "-A"], None);
    git(
        root,
        &["commit", "-q", "--allow-empty", "-m", msg],
        Some(date),
    );
}

fn file<'a>(report: &'a Report, path: &str) -> &'a FileRecord {
    report
        .files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{path} not scanned"))
}

fn rules(f: &FileRecord) -> Vec<&str> {
    f.receipt.iter().map(|l| l.rule.as_str()).collect()
}

/// Worked-example repo: history spans 100 days, 25+ commits, plus one untracked file.
fn worked_examples_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let now = now();
    git(root, &["init", "-q"], None);

    write(root, "CLAUDE.md", "# Rules\nFollow docs/PLAN.md.\n");
    write(root, "README.md", "# Demo\nRun `npm start`.\n");
    write(root, "package.json", "{\"name\": \"demo\"}\n");
    write(root, "vite.config.ts", "export default {}\n");
    write(
        root,
        "docs/architecture_v1_old.md",
        "# Old architecture\nNobody links here.\n",
    );
    write(root, "docs/PLAN.md", "# Plan\nShip it.\n");
    write(
        root,
        "src/main.ts",
        "import { used } from './utils/used'\nimport data from './data/dump.json'\nused(data)\n",
    );
    write(
        root,
        "src/utils/used.ts",
        "export const used = (x: unknown) => x\n",
    );
    write(
        root,
        "src/data/dump.json",
        &format!("{{\"rows\": \"{}\"}}", "x".repeat(160_000)),
    );
    let csv = format!("a,b\n{}", "1,2\n".repeat(200));
    write(root, "data/run1/out.csv", &csv);
    write(root, "data/run2/out.csv", &csv);
    commit_all(root, "initial", now - 100 * DAY);

    write(
        root,
        "src/utils/format.ts",
        "export const format = (s: string) => s.trim()\n",
    );
    commit_all(root, "add format", now - 70 * DAY);

    for i in 0..25 {
        commit_all(root, &format!("work {i}"), now - 30 * DAY + i * 3600);
    }

    write(root, "NOTES.md", "# Notes\nscratch thoughts\n");
    commit_all(root, "notes", now - DAY);

    write(root, "scratch.py", "print('trying something')\n");
    dir
}

#[test]
fn worked_examples_match_plan() {
    let dir = worked_examples_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();

    // 1. Old, unlinked, *_old doc: orphan 40 + strong name 30 + stale 20.
    let f = file(&r, "docs/architecture_v1_old.md");
    assert_eq!(
        rules(f),
        ["noise.orphan.doc", "noise.name.strong", "noise.stale"]
    );
    assert_eq!((f.score, f.tier), (90, Tier::Safe));

    // 2. Untracked scratch file in the root: orphan 30 + strong name 30 + untracked 20.
    let f = file(&r, "scratch.py");
    assert_eq!(
        rules(f),
        [
            "noise.orphan.code",
            "noise.name.strong",
            "noise.git.untracked_root"
        ]
    );
    assert_eq!((f.score, f.tier), (80, Tier::Safe));

    // 3. Plan doc linked from CLAUDE.md stays healthy despite its name.
    let f = file(&r, "docs/PLAN.md");
    assert!(rules(f).contains(&"value.referenced_by_instructions"));
    assert!(
        f.receipt
            .iter()
            .any(|l| l.reason == "Referenced from CLAUDE.md")
    );
    assert_eq!(f.tier, Tier::Healthy);

    // 4. Unlinked NOTES.md edited yesterday: orphan 40 + weak name 20 - recent 20.
    let f = file(&r, "NOTES.md");
    assert_eq!(
        rules(f),
        [
            "noise.orphan.doc",
            "noise.name.weak",
            "value.recently_modified"
        ]
    );
    assert_eq!((f.score, f.tier), (40, Tier::Review));

    // 5. Unreferenced code, 70 days old: orphan 30 + stale 20.
    let f = file(&r, "src/utils/format.ts");
    assert_eq!(rules(f), ["noise.orphan.code", "noise.stale"]);
    assert_eq!((f.score, f.tier), (50, Tier::Review));

    // 6. Big referenced JSON: bulk 15 (+ stale 20), still healthy.
    let f = file(&r, "src/data/dump.json");
    assert!(rules(f).contains(&"noise.bulk.data"));
    assert_eq!(f.tier, Tier::Healthy);
}

#[test]
fn duplicate_flags_only_the_later_copy() {
    let dir = worked_examples_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();
    let copy = file(&r, "data/run2/out.csv");
    let dup = copy
        .receipt
        .iter()
        .find(|l| l.rule == "noise.duplicate")
        .expect("duplicate flagged");
    assert_eq!(dup.reason, "Byte-identical copy of data/run1/out.csv");
    assert!(!rules(file(&r, "data/run1/out.csv")).contains(&"noise.duplicate"));
}

#[test]
fn false_positive_traps_stay_healthy() {
    let dir = worked_examples_repo();
    let r = scan(dir.path(), &ScanOptions::default()).unwrap();

    for path in ["CLAUDE.md", "README.md", "package.json"] {
        let f = file(&r, path);
        assert!(f.protected.is_some(), "{path} should be protected");
        assert_eq!((f.score, f.tier), (0, Tier::Healthy), "{path}");
    }
    // Entrypoints and config loaded by convention are never orphans.
    for path in ["src/main.ts", "vite.config.ts"] {
        assert!(
            !rules(file(&r, path)).contains(&"noise.orphan.code"),
            "{path}"
        );
    }
    // Imported via `./utils/used`.
    assert!(!rules(file(&r, "src/utils/used.ts")).contains(&"noise.orphan.code"));
    assert_eq!(r.tiers.safe_files, 2);
}

#[test]
fn python_imports_count_as_references() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "app/__init__.py", "");
    write(
        root,
        "app/main.py",
        "from app.config import SETTINGS\nimport helpers\n",
    );
    write(root, "app/config.py", "SETTINGS = {}\n");
    write(root, "app/helpers.py", "def helper(): pass\n");
    write(root, "app/unused_helper.py", "def nothing(): pass\n");
    let r = scan(root, &ScanOptions::default()).unwrap();

    assert!(r.git.is_none());
    for path in ["app/config.py", "app/helpers.py"] {
        assert!(
            !rules(file(&r, path)).contains(&"noise.orphan.code"),
            "{path}"
        );
    }
    let f = file(&r, "app/unused_helper.py");
    // Outside git, a freshly written file also gets the recency credit: 30 - 20.
    assert_eq!(rules(f), ["noise.orphan.code", "value.recently_modified"]);
    assert_eq!((f.score, f.tier), (10, Tier::Healthy));
}

#[test]
fn ignore_files_do_not_count_as_references() {
    // Writing a path into an agent exclusion file (what `ctx-clean ignore` does)
    // must not make the file "referenced".
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/main.py", "print('hi')\n");
    write(root, "scratch_backup.py", "print('x')\n");
    write(root, ".cursorignore", "scratch_backup.py\n");
    write(root, ".codeiumignore", "scratch_backup.py\n");
    write(
        root,
        ".claude/settings.local.json",
        r#"{"permissions": {"deny": ["Read(./scratch_backup.py)"]}}"#,
    );
    let r = scan(root, &ScanOptions::default()).unwrap();
    let f = file(&r, "scratch_backup.py");
    assert!(file(&r, ".codeiumignore").protected.is_some());
    assert!(
        rules(f).contains(&"noise.orphan.code"),
        "ignore-file mentions must not count as references: {:?}",
        rules(f)
    );
}
