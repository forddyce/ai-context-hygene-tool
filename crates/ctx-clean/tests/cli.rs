use std::fs;
use std::process::Command;

fn ctx_clean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ctx-clean"))
}

#[test]
fn tui_requires_interactive_terminal() {
    let out = ctx_clean().arg("tui").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("requires an interactive terminal")
    );
    assert!(out.stdout.is_empty());
}

#[test]
fn tui_help_lists_scan_options() {
    let out = ctx_clean().args(["tui", "--help"]).output().unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("--include-ignored")
    );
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
fn configured_tokenizer_is_used_and_identified_by_scan_and_check() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("CLAUDE.md"), "hello world").unwrap();
    fs::write(
        dir.path().join(".ctxcleanrc.json"),
        r#"{"tokenizer":"cl100k_base"}"#,
    )
    .unwrap();
    for command in ["scan", "check"] {
        let out = ctx_clean().arg(command).arg(dir.path()).output().unwrap();
        assert!(out.status.success());
        assert!(
            String::from_utf8(out.stdout)
                .unwrap()
                .contains("Token estimator: cl100k_base")
        );
        let out = ctx_clean()
            .args([command, "--json"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["token_estimator"], "cl100k_base");
        assert_eq!(json["totals"]["always_loaded_tokens"], 2);
    }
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

/// Outside git: unreferenced `notes_old.md` = orphan 40 + strong name 30 - recent 20 = 50 (review).
fn noisy_dir() -> tempfile::TempDir {
    let dir = sample_dir();
    fs::write(dir.path().join("notes_old.md"), "stale idea\n").unwrap();
    dir
}

#[test]
fn check_prints_receipts() {
    let dir = noisy_dir();
    let out = ctx_clean().arg("check").arg(dir.path()).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("REVIEW FIRST"), "{stdout}");
    assert!(
        stdout.contains("notes_old.md  |  ~3 tokens  |  Score: 50 [REVIEW FIRST]"),
        "{stdout}"
    );
    assert!(stdout.contains("├─ +40  Unreferenced"), "{stdout}");
    assert!(stdout.contains("noise.name.strong"), "{stdout}");
    assert!(stdout.contains("└─ -20  Recently modified"), "{stdout}");
}

#[test]
fn check_fail_on_sets_exit_code() {
    let dir = noisy_dir();
    let code = |tier: &str| {
        ctx_clean()
            .args(["check", "--fail-on", tier])
            .arg(dir.path())
            .output()
            .unwrap()
            .status
            .code()
    };
    assert_eq!(code("review"), Some(1));
    assert_eq!(code("safe"), Some(0));
}

#[test]
fn check_reports_drift() {
    let dir = sample_dir();
    fs::write(
        dir.path().join("AGENTS.md"),
        "Start at `src/missing.py` and run `make test`.\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        ctx_clean()
            .arg("check")
            .args(extra)
            .arg(dir.path())
            .output()
            .unwrap()
    };
    let out = run(&[]);
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("Context drift  2 findings"), "{stdout}");
    assert!(
        stdout.contains("AGENTS.md:1  Path does not exist: src/missing.py"),
        "{stdout}"
    );
    assert!(
        stdout.contains("`make test`: no Makefile found"),
        "{stdout}"
    );
    assert_eq!(run(&["--fail-on", "drift"]).status.code(), Some(1));
    assert_eq!(run(&["--fail-on", "safe"]).status.code(), Some(0));
}

#[test]
fn ignore_dry_run_and_apply() {
    let dir = sample_dir();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    let root = dir.path().to_path_buf();
    let dry = ctx_clean()
        .args(["ignore", "main.py", "--root"])
        .arg(&root)
        .arg("--dry-run")
        .output()
        .unwrap();
    assert!(dry.status.success());
    let stdout = String::from_utf8(dry.stdout).unwrap();
    assert!(stdout.contains("Dry run"), "{stdout}");
    assert!(stdout.contains(".cursorignore"), "{stdout}");
    assert!(!root.join(".cursorignore").exists());

    // Without --yes on a non-terminal, the command refuses.
    let out = ctx_clean()
        .args(["ignore", "main.py", "--root"])
        .arg(&root)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(!root.join(".cursorignore").exists());

    let out = ctx_clean()
        .args(["ignore", "main.py", "--root"])
        .arg(&root)
        .arg("--yes")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = fs::read_to_string(root.join(".cursorignore")).unwrap();
    assert!(text.contains("main.py"));

    // Manifest lists the entry, restore removes it.
    let list = ctx_clean()
        .args(["restore", "--list", "--root"])
        .arg(&root)
        .output()
        .unwrap();
    let stdout = String::from_utf8(list.stdout).unwrap();
    assert!(stdout.contains("ignore"), "{stdout}");
    let out = ctx_clean()
        .args(["restore", "--root"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!root.join(".cursorignore").exists());
}

#[test]
fn windsurf_and_all_agent_choices_write_codeiumignore() {
    for agent in ["windsurf", "all"] {
        let dir = sample_dir();
        let dry = ctx_clean()
            .args(["ignore", "main.py", "--agent", agent, "--dry-run", "--root"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(
            dry.status.success(),
            "{}",
            String::from_utf8_lossy(&dry.stderr)
        );
        assert!(
            String::from_utf8(dry.stdout)
                .unwrap()
                .contains(".codeiumignore")
        );
        assert!(!dir.path().join(".codeiumignore").exists());
        let out = ctx_clean()
            .args(["ignore", "main.py", "--agent", agent, "--yes", "--root"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(
            fs::read_to_string(dir.path().join(".codeiumignore"))
                .unwrap()
                .contains("main.py")
        );
        let out = ctx_clean()
            .args(["restore", "--root"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(!dir.path().join(".codeiumignore").exists());
        assert!(dir.path().join("main.py").exists());
        assert!(!dir.path().join(".codexignore").exists());
    }
}

#[test]
fn unsupported_codex_writer_is_rejected_without_writes() {
    let dir = sample_dir();
    let out = ctx_clean()
        .args(["ignore", "main.py", "--agent", "codex", "--yes", "--root"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(!dir.path().join(".codex").exists());
    assert!(!dir.path().join(".codexignore").exists());
    assert!(!dir.path().join(".ctx-clean").exists());
}

#[test]
fn archive_and_restore() {
    let dir = sample_dir();
    let root = dir.path().to_path_buf();
    let out = ctx_clean()
        .args(["archive", "main.py", "--root"])
        .arg(&root)
        .arg("--yes")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!root.join("main.py").exists());
    assert!(root.join(".ctx-archive/main.py").exists());
    assert!(root.join(".gitignore").exists());

    let out = ctx_clean()
        .args(["restore", "--root"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(root.join("main.py").exists());
}

#[test]
fn action_missing_file_fails() {
    let dir = sample_dir();
    let out = ctx_clean()
        .args(["archive", "nope.txt", "--root"])
        .arg(dir.path())
        .arg("--yes")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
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
