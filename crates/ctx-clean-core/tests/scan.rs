use std::fs;
use std::path::Path;
use std::process::Command;

use ctx_clean_core::{FileKind, ScanOptions, scan};

fn write(root: &Path, path: &str, content: &[u8]) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, content).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// A small repo: two commits, one ignored build dir, one untracked file, one binary.
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, ".gitignore", b"target/\n");
    write(root, "CLAUDE.md", "# Rules\n".repeat(10).as_bytes());
    write(root, "src/main.rs", b"fn main() {}\n");
    write(root, "docs/old.md", b"old plan\n");
    write(root, "target/debug/out.txt", "x".repeat(4000).as_bytes());
    write(root, "logo.png", b"\x89PNG\r\n\x1a\n\0\0\0");
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "first"]);
    write(root, "src/main.rs", b"fn main() { println!(\"hi\"); }\n");
    git(root, &["commit", "-q", "-am", "second"]);
    write(root, "scratch.py", b"print(1)\n");
    dir
}

#[test]
fn scans_repo_respecting_gitignore() {
    let dir = fixture();
    let report = scan(dir.path(), &ScanOptions::default()).unwrap();

    let paths: Vec<_> = report.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            ".gitignore",
            "CLAUDE.md",
            "docs/old.md",
            "scratch.py",
            "src/main.rs"
        ]
    );
    assert_eq!(report.totals.skipped_binary, 1);
    assert_eq!(report.totals.files, 5);
    assert_eq!(
        report.totals.tokens,
        report.files.iter().map(|f| f.tokens).sum::<u64>()
    );

    let claude = report.files.iter().find(|f| f.path == "CLAUDE.md").unwrap();
    assert_eq!(claude.kind, FileKind::AgentInstruction);
    assert!(claude.always_loaded);
    assert_eq!(claude.tokens, 20); // 80 chars / 4
    assert_eq!(report.totals.always_loaded_tokens, 20);
}

#[test]
fn collects_git_metadata() {
    let dir = fixture();
    let report = scan(dir.path(), &ScanOptions::default()).unwrap();

    let git = report.git.as_ref().unwrap();
    assert_eq!(git.total_commits, 2);
    assert!(git.head_commit_time.is_some());

    let file = |p: &str| {
        report
            .files
            .iter()
            .find(|f| f.path == p)
            .unwrap()
            .git
            .clone()
            .unwrap()
    };
    let main = file("src/main.rs");
    assert!(main.tracked);
    assert_eq!(main.commits_since, Some(0));

    let old = file("docs/old.md");
    assert!(old.tracked);
    assert_eq!(old.commits_since, Some(1));

    let scratch = file("scratch.py");
    assert!(!scratch.tracked);
    assert_eq!(scratch.last_commit_time, None);
}

#[test]
fn include_ignored_adds_build_output() {
    let dir = fixture();
    let report = scan(
        dir.path(),
        &ScanOptions {
            include_ignored: true,
        },
    )
    .unwrap();
    let out = report
        .files
        .iter()
        .find(|f| f.path == "target/debug/out.txt")
        .expect("ignored file is scanned");
    assert_eq!(out.kind, FileKind::Build);
    assert_eq!(out.tokens, 1000);
    assert!(!report.files.iter().any(|f| f.path.starts_with(".git/")));
}

#[test]
fn works_outside_git() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "notes.md", b"hello world!");
    let report = scan(dir.path(), &ScanOptions::default()).unwrap();
    assert!(report.git.is_none());
    assert_eq!(report.files.len(), 1);
    assert!(report.files[0].git.is_none());
    assert_eq!(report.files[0].tokens, 3);
}

#[test]
fn report_serializes_to_json() {
    let dir = fixture();
    let report = scan(dir.path(), &ScanOptions::default()).unwrap();
    let json: serde_json::Value = serde_json::to_value(&report).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["files"][1]["kind"], "agent_instruction");
    assert_eq!(
        json["by_kind"].as_array().unwrap().len(),
        report.by_kind.len()
    );
}
