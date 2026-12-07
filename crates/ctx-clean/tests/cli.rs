use std::fs;
use std::process::Command;

fn ctx_clean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ctx-clean"))
}

#[test]
fn prints_version() {
    let out = ctx_clean().arg("--version").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("ctx-clean {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn prints_help_without_args() {
    let out = ctx_clean().output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("Usage: ctx-clean")
    );
}

fn sample_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("AGENTS.md"), "a".repeat(400)).unwrap();
    fs::write(dir.path().join("main.py"), "print('hi')\n").unwrap();
    dir
}

#[test]
fn scan_prints_summary() {
    let dir = sample_dir();
    let out = ctx_clean().arg("scan").arg(dir.path()).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("2 files"), "{stdout}");
    assert!(
        stdout.contains("Always-loaded  1 file        ~100 tokens"),
        "{stdout}"
    );
    assert!(stdout.contains("not a git repository"), "{stdout}");
}

#[test]
fn scan_json_output() {
    let dir = sample_dir();
    let out = ctx_clean()
        .args(["scan", "--json"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["totals"]["files"], 2);
    assert_eq!(json["totals"]["always_loaded_tokens"], 100);
}

#[test]
fn scan_missing_path_fails() {
    let out = ctx_clean()
        .args(["scan", "/definitely/not/here"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("cannot access")
    );
}
