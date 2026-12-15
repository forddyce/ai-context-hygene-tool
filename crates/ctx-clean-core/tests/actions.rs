//! Integration tests for safe actions: ignore, archive, trash (dry-run), restore.

use std::fs;

use ctx_clean_core::{ActionKind, ActionRequest, AgentKind, ClaudeTarget, actions, detect_agents};

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("noise.md"), "junk\n").unwrap();
    fs::create_dir_all(dir.path().join("docs")).unwrap();
    fs::write(dir.path().join("docs/old.md"), "old\n").unwrap();
    dir
}

fn req(action: ActionKind, paths: &[&str], dry_run: bool) -> ActionRequest {
    ActionRequest {
        action,
        paths: paths.iter().map(|s| s.to_string()).collect(),
        agents: None,
        claude_target: ClaudeTarget::Local,
        dry_run,
    }
}

#[test]
fn dry_run_changes_nothing() {
    let dir = repo();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    let out =
        actions::run_action(dir.path(), &req(ActionKind::Ignore, &["noise.md"], true)).unwrap();
    assert!(!out.changes.is_empty());
    assert!(out.entry_id.is_none());
    assert!(!dir.path().join(".cursorignore").exists());
    assert!(!dir.path().join(".ctx-clean").exists());
}

#[test]
fn ignore_writes_detected_agents_only() {
    let dir = repo();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    fs::create_dir(dir.path().join(".claude")).unwrap();
    assert_eq!(
        detect_agents(dir.path()),
        vec![AgentKind::Cursor, AgentKind::Claude]
    );

    let out =
        actions::run_action(dir.path(), &req(ActionKind::Ignore, &["noise.md"], false)).unwrap();
    assert!(out.entry_id.is_some());

    let ignore = fs::read_to_string(dir.path().join(".cursorignore")).unwrap();
    assert!(ignore.contains("noise.md"));
    // Claude detected → settings.local.json gets Read() deny rules.
    let settings: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.path().join(".claude/settings.local.json")).unwrap(),
    )
    .unwrap();
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    assert_eq!(deny[0], "Read(./noise.md)");
    // Undetected agents get no file.
    assert!(!dir.path().join(".aiderignore").exists());
    assert!(!dir.path().join(".geminiignore").exists());
}

#[test]
fn ignore_directories_and_dedup() {
    let dir = repo();
    let mut r = req(ActionKind::Ignore, &["docs"], false);
    r.agents = Some(vec![AgentKind::Cursor]);
    actions::run_action(dir.path(), &r).unwrap();
    let text = fs::read_to_string(dir.path().join(".cursorignore")).unwrap();
    assert!(text.contains("docs/"), "dirs get a trailing slash: {text}");
    // Second run adds nothing.
    let out = actions::run_action(dir.path(), &r).unwrap();
    assert!(out.changes.is_empty());
    assert!(out.entry_id.is_none());
}

#[test]
fn claude_shared_target_and_preserve_keys() {
    let dir = repo();
    fs::create_dir(dir.path().join(".claude")).unwrap();
    fs::write(
        dir.path().join(".claude/settings.json"),
        r#"{"env": {"A": "1"}, "permissions": {"allow": ["Bash(ls)"]}}"#,
    )
    .unwrap();
    let mut r = req(ActionKind::Ignore, &["noise.md"], false);
    r.claude_target = ClaudeTarget::Shared;
    actions::run_action(dir.path(), &r).unwrap();
    let v: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.path().join(".claude/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(v["env"]["A"], "1", "existing keys preserved");
    assert_eq!(v["permissions"]["allow"][0], "Bash(ls)");
    assert_eq!(v["permissions"]["deny"][0], "Read(./noise.md)");
    assert!(
        !dir.path().join(".claude/settings.local.json").exists(),
        "shared target doesn't create the local file"
    );
}

#[test]
fn claude_corrupt_settings_not_clobbered() {
    let dir = repo();
    fs::create_dir(dir.path().join(".claude")).unwrap();
    let bad = dir.path().join(".claude/settings.local.json");
    fs::write(&bad, "{not json").unwrap();
    let mut r = req(ActionKind::Ignore, &["noise.md"], false);
    r.agents = Some(vec![AgentKind::Claude]);
    let out = actions::run_action(dir.path(), &r).unwrap();
    assert_eq!(fs::read_to_string(&bad).unwrap(), "{not json");
    assert!(out.warnings.iter().any(|w| w.contains("not valid JSON")));
}

#[test]
fn windsurf_markers_are_detected_without_inferring_codex_support() {
    for marker in [".windsurf", ".windsurfrules", ".codeiumignore"] {
        let dir = repo();
        if marker == ".windsurf" {
            fs::create_dir(dir.path().join(marker)).unwrap();
        } else {
            fs::write(dir.path().join(marker), "").unwrap();
        }
        assert_eq!(
            serde_json::to_value(detect_agents(dir.path())).unwrap(),
            serde_json::json!(["windsurf"])
        );
        let preview =
            actions::run_action(dir.path(), &req(ActionKind::Ignore, &["noise.md"], true)).unwrap();
        assert_eq!(preview.changes.len(), 1);
        assert_eq!(preview.changes[0].file, ".codeiumignore");
    }
    let dir = repo();
    fs::create_dir(dir.path().join(".codex")).unwrap();
    fs::write(dir.path().join("AGENTS.md"), "instructions").unwrap();
    assert!(detect_agents(dir.path()).is_empty());
}

#[test]
fn windsurf_ignore_preview_apply_dedup_and_restore() {
    let dir = repo();
    fs::write(dir.path().join(".codeiumignore"), "*.log\nnoise.md\n").unwrap();
    let mut request = req(ActionKind::Ignore, &["noise.md", "docs"], true);
    request.agents = Some(vec![
        serde_json::from_value(serde_json::json!("windsurf")).unwrap(),
    ]);
    let preview = actions::run_action(dir.path(), &request).unwrap();
    assert_eq!(preview.changes.len(), 1);
    assert_eq!(preview.changes[0].file, ".codeiumignore");
    assert!(!dir.path().join(".ctx-clean").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join(".codeiumignore")).unwrap(),
        "*.log\nnoise.md\n"
    );
    request.dry_run = false;
    let applied = actions::run_action(dir.path(), &request).unwrap();
    assert!(
        fs::read_to_string(dir.path().join(".codeiumignore"))
            .unwrap()
            .contains("docs/")
    );
    assert!(
        actions::run_action(dir.path(), &request)
            .unwrap()
            .changes
            .is_empty()
    );
    let manifest = actions::manifest(dir.path()).unwrap();
    assert_eq!(
        serde_json::to_value(manifest.entries[0].items[0].agent).unwrap(),
        "windsurf"
    );
    actions::restore(dir.path(), applied.entry_id.as_deref()).unwrap();
    let text = fs::read_to_string(dir.path().join(".codeiumignore")).unwrap();
    assert!(text.contains("*.log\nnoise.md\n"));
    assert!(!text.contains("docs/"));
    assert!(!dir.path().join(".windsurfignore").exists());
    assert!(!dir.path().join(".codexignore").exists());
}

#[test]
fn configured_windsurf_target_creates_a_restorable_ignore_file() {
    let dir = repo();
    fs::write(
        dir.path().join(".ctxcleanrc.json"),
        r#"{"agents":["windsurf"]}"#,
    )
    .unwrap();
    let outcome =
        actions::run_action(dir.path(), &req(ActionKind::Ignore, &["noise.md"], false)).unwrap();
    assert!(
        fs::read_to_string(dir.path().join(".codeiumignore"))
            .unwrap()
            .contains("noise.md")
    );
    assert!(dir.path().join("noise.md").exists());
    actions::restore(dir.path(), outcome.entry_id.as_deref()).unwrap();
    assert!(!dir.path().join(".codeiumignore").exists());
    assert!(dir.path().join("noise.md").exists());
}

#[test]
fn ignore_no_agents_warns() {
    let dir = repo();
    let out =
        actions::run_action(dir.path(), &req(ActionKind::Ignore, &["noise.md"], false)).unwrap();
    assert!(out.changes.is_empty());
    assert!(out.warnings.iter().any(|w| w.contains("no agent")));
}

#[test]
fn archive_moves_and_restores() {
    let dir = repo();
    let out = actions::run_action(
        dir.path(),
        &req(ActionKind::Archive, &["docs/old.md", "noise.md"], false),
    )
    .unwrap();
    assert!(!dir.path().join("docs/old.md").exists());
    assert!(dir.path().join(".ctx-archive/docs/old.md").exists());
    assert!(dir.path().join(".ctx-archive/noise.md").exists());
    let gitignore = fs::read_to_string(dir.path().join(".gitignore")).unwrap();
    assert!(gitignore.contains(".ctx-archive/"));
    assert!(gitignore.contains(".ctx-clean/"));

    let id = out.entry_id.unwrap();
    let r = actions::restore(dir.path(), Some(&id)).unwrap();
    assert_eq!(r.restored.len(), 2);
    assert!(dir.path().join("docs/old.md").exists());
    assert!(!dir.path().join(".ctx-archive/docs/old.md").exists());
}

#[test]
fn archive_dry_run_no_state() {
    let dir = repo();
    let out =
        actions::run_action(dir.path(), &req(ActionKind::Archive, &["noise.md"], true)).unwrap();
    assert!(out.changes.iter().any(|c| c.file == ".gitignore"));
    assert!(!dir.path().join(".ctx-archive").exists());
    assert!(!dir.path().join(".gitignore").exists());
    assert!(!dir.path().join(".ctx-clean").exists());
}

#[test]
fn trash_dry_run_keeps_file() {
    let dir = repo();
    let out =
        actions::run_action(dir.path(), &req(ActionKind::Trash, &["noise.md"], true)).unwrap();
    assert_eq!(out.changes.len(), 1);
    assert!(dir.path().join("noise.md").exists());
}

#[test]
fn reject_bad_paths() {
    let dir = repo();
    for bad in [
        "../outside.txt",
        "/etc/passwd",
        ".ctx-clean/manifest.json",
        ".git/config",
    ] {
        assert!(
            actions::run_action(dir.path(), &req(ActionKind::Archive, &[bad], false)).is_err(),
            "{bad} should be rejected"
        );
    }
    // Missing file rejected up front.
    assert!(
        actions::run_action(dir.path(), &req(ActionKind::Archive, &["nope.txt"], false)).is_err()
    );
}

#[test]
fn restore_removes_ignore_lines() {
    let dir = repo();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    let mut r = req(ActionKind::Ignore, &["noise.md", "docs"], false);
    r.agents = Some(vec![AgentKind::Cursor]);
    let out = actions::run_action(dir.path(), &r).unwrap();
    actions::restore(dir.path(), out.entry_id.as_deref()).unwrap();
    // The file was created by us and is now empty → removed entirely.
    assert!(!dir.path().join(".cursorignore").exists());
}

#[test]
fn restore_keeps_preexisting_ignore_content() {
    let dir = repo();
    fs::write(dir.path().join(".cursorignore"), "*.log\n").unwrap();
    let mut r = req(ActionKind::Ignore, &["noise.md"], false);
    r.agents = Some(vec![AgentKind::Cursor]);
    let out = actions::run_action(dir.path(), &r).unwrap();
    actions::restore(dir.path(), out.entry_id.as_deref()).unwrap();
    let text = fs::read_to_string(dir.path().join(".cursorignore")).unwrap();
    assert!(text.contains("*.log"));
    assert!(!text.contains("noise.md"));
}

#[test]
fn restore_by_prefix_and_all() {
    let dir = repo();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    let mut r = req(ActionKind::Ignore, &["noise.md"], false);
    r.agents = Some(vec![AgentKind::Cursor]);
    let out = actions::run_action(dir.path(), &r).unwrap();
    let id = out.entry_id.unwrap();
    // Prefix match works.
    let res = actions::restore(dir.path(), Some(&id[..8])).unwrap();
    assert_eq!(res.restored.len(), 1);
    // Already undone → a warning, no duplicate changes.
    let res = actions::restore(dir.path(), Some(&id)).unwrap();
    assert!(res.warnings.iter().any(|w| w.contains("already undone")));
}

#[test]
fn manifest_persists_and_scans_skip_state_dirs() {
    let dir = repo();
    actions::run_action(dir.path(), &req(ActionKind::Archive, &["noise.md"], false)).unwrap();
    let m = actions::list_manifest(dir.path()).unwrap();
    assert_eq!(m.entries.len(), 1);
    assert_eq!(m.entries[0].action, ActionKind::Archive);

    // The scanner never walks .ctx-archive/.ctx-clean even with --include-ignored.
    let report = ctx_clean_core::scan(
        dir.path(),
        &ctx_clean_core::ScanOptions {
            include_ignored: true,
        },
    )
    .unwrap();
    assert!(report.files.iter().all(|f| !f.path.starts_with(".ctx-")));
}

#[test]
fn ignore_via_absolute_path_inside_root() {
    let dir = repo();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    let abs = dir.path().join("noise.md").display().to_string();
    let mut r = req(ActionKind::Ignore, &[&abs], false);
    r.agents = Some(vec![AgentKind::Cursor]);
    let out = actions::run_action(dir.path(), &r).unwrap();
    assert!(out.changes.iter().any(|c| c.file == ".cursorignore"));
}

#[test]
fn path_outside_root_rejected() {
    let dir = repo();
    let outside = tempfile::tempdir().unwrap();
    let abs = outside.path().join("outside.txt");
    fs::write(&abs, "x").unwrap();
    let r = req(ActionKind::Archive, &[abs.to_str().unwrap()], false);
    assert!(actions::run_action(dir.path(), &r).is_err());
    assert_eq!(fs::read_to_string(&abs).unwrap(), "x");
}
