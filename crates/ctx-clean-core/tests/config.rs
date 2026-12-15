use std::fs;

use ctx_clean_core::{ActionKind, ActionRequest, ClaudeTarget, ScanOptions, actions, scan};

#[test]
fn validates_config_and_rejects_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    for text in [
        r#"{"safe_threshold":20}"#,
        r#"{"review_threshold":90,"safe_threshold":80}"#,
        r#"{"typo":true}"#,
        r#"{"protected_patterns":["!private/**"]}"#,
        "not json",
    ] {
        fs::write(dir.path().join(".ctxcleanrc.json"), text).unwrap();
        assert!(scan(dir.path(), &ScanOptions::default()).is_err(), "{text}");
    }
}

#[test]
fn config_protection_is_reported_and_enforced_by_actions() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("private")).unwrap();
    fs::write(dir.path().join("private/notes_old.md"), "keep me").unwrap();
    fs::write(
        dir.path().join(".ctxcleanrc.json"),
        r#"{"protected_patterns":["private/**"]}"#,
    )
    .unwrap();
    let report = scan(dir.path(), &ScanOptions::default()).unwrap();
    let file = report
        .files
        .iter()
        .find(|f| f.path == "private/notes_old.md")
        .unwrap();
    assert!(file.protected.is_some());
    assert_eq!(file.score, 0);
    for path in ["private/notes_old.md", "private", ".ctxcleanrc.json"] {
        let result = actions::run_action(
            dir.path(),
            &ActionRequest {
                action: ActionKind::Archive,
                paths: vec![path.into()],
                agents: None,
                claude_target: ClaudeTarget::Local,
                dry_run: false,
            },
        );
        assert!(result.is_err(), "{path}");
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("private/notes_old.md")).unwrap(),
        "keep me"
    );
}

#[test]
fn thresholds_and_agent_defaults_are_applied() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("scratch.txt"), "sample").unwrap();
    fs::write(
        dir.path().join(".ctxcleanrc.json"),
        r#"{"review_threshold":60,"safe_threshold":90,"agents":["cursor"]}"#,
    )
    .unwrap();
    let config = ctx_clean_core::config::Config::load(dir.path()).unwrap();
    assert_eq!(config.tier(59), ctx_clean_core::Tier::Healthy);
    assert_eq!(config.tier(60), ctx_clean_core::Tier::Review);
    assert_eq!(config.tier(89), ctx_clean_core::Tier::Review);
    assert_eq!(config.tier(90), ctx_clean_core::Tier::Safe);
    let outcome = actions::run_action(
        dir.path(),
        &ActionRequest {
            action: ActionKind::Ignore,
            paths: vec!["scratch.txt".into()],
            agents: None,
            claude_target: ClaudeTarget::Local,
            dry_run: true,
        },
    )
    .unwrap();
    assert!(!outcome.changes.is_empty());
    assert!(!dir.path().join(".cursorignore").exists());
}

#[test]
fn dependency_allowlist_suppresses_only_named_packages() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"declared":"1"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.js"),
        "import a from 'allowed';\nimport b from 'missing';\nimport c from 'declared';",
    )
    .unwrap();
    fs::write(
        dir.path().join(".ctxcleanrc.json"),
        r#"{"dependency_allowlist":["allowed"]}"#,
    )
    .unwrap();
    let report = scan(dir.path(), &ScanOptions::default()).unwrap();
    assert_eq!(report.deps.len(), 1);
    assert_eq!(report.deps[0].package, "missing");
}
