//! Safe, reversible cleanup actions: ignore (per-agent), archive, trash, restore.
//!
//! Every action supports a dry run that returns the exact change list. Applied
//! actions are recorded in `.ctx-clean/manifest.json` so `restore` can undo them.
//! Nothing here ever hard-deletes a file.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Directory holding the action manifest.
pub const STATE_DIR: &str = ".ctx-clean";
/// Directory archived files are moved into.
pub const ARCHIVE_DIR: &str = ".ctx-archive";
const MANIFEST_FILE: &str = "manifest.json";
const IGNORE_MARKER: &str = "# Added by ctx-clean";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Add paths to each detected agent's exclusion mechanism (files stay on disk).
    Ignore,
    /// Move paths into `.ctx-archive/` (auto-ignored by git).
    Archive,
    /// Move paths to the OS trash.
    Trash,
}

impl ActionKind {
    pub fn label(self) -> &'static str {
        match self {
            ActionKind::Ignore => "ignore",
            ActionKind::Archive => "archive",
            ActionKind::Trash => "trash",
        }
    }
}

/// An agent whose context can be limited. Detected per repo, or chosen explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Cursor,
    Aider,
    JetBrains,
    Gemini,
    Claude,
    Windsurf,
}

impl AgentKind {
    pub const ALL: [AgentKind; 6] = [
        AgentKind::Cursor,
        AgentKind::Aider,
        AgentKind::JetBrains,
        AgentKind::Gemini,
        AgentKind::Claude,
        AgentKind::Windsurf,
    ];

    /// gitignore-syntax file this agent reads, if it uses one.
    fn ignore_file(self) -> Option<&'static str> {
        match self {
            AgentKind::Cursor => Some(".cursorignore"),
            AgentKind::Aider => Some(".aiderignore"),
            AgentKind::JetBrains => Some(".aiignore"),
            AgentKind::Gemini => Some(".geminiignore"),
            AgentKind::Claude => None,
            AgentKind::Windsurf => Some(".codeiumignore"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentKind::Cursor => "Cursor",
            AgentKind::Aider => "Aider",
            AgentKind::JetBrains => "JetBrains AI",
            AgentKind::Gemini => "Gemini CLI",
            AgentKind::Claude => "Claude Code",
            AgentKind::Windsurf => "Windsurf",
        }
    }
}

/// Which Claude settings file receives `permissions.deny` rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeTarget {
    /// `.claude/settings.local.json` (personal, gitignored by convention).
    #[default]
    Local,
    /// `.claude/settings.json` (shared with the team).
    Shared,
}

impl ClaudeTarget {
    fn file(self) -> &'static str {
        match self {
            ClaudeTarget::Local => ".claude/settings.local.json",
            ClaudeTarget::Shared => ".claude/settings.json",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActionRequest {
    pub action: ActionKind,
    /// Repo-relative paths (files or directories).
    pub paths: Vec<String>,
    /// Agents to write ignore rules for. `None` = auto-detect.
    pub agents: Option<Vec<AgentKind>>,
    pub claude_target: ClaudeTarget,
    pub dry_run: bool,
}

/// One concrete change an action will make (or made).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedChange {
    /// What changes on disk, e.g. `.cursorignore` or `docs/old.md`.
    pub file: String,
    /// Human-readable description, e.g. `append "docs/old.md"`.
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ActionOutcome {
    pub dry_run: bool,
    pub changes: Vec<PlannedChange>,
    pub warnings: Vec<String>,
    /// Manifest entry id, set when the action was applied.
    pub entry_id: Option<String>,
}

/// One path inside a manifest entry, with everything needed to undo it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestItem {
    /// Original repo-relative path.
    pub path: String,
    /// Ignore: file the rule was written to. Archive: repo-relative archive path.
    pub target: Option<String>,
    /// Ignore: the exact line/rule added.
    pub rule: Option<String>,
    /// Ignore: the agent this rule was written for.
    pub agent: Option<AgentKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub id: String,
    /// Unix timestamp.
    pub time: i64,
    pub action: ActionKind,
    pub items: Vec<ManifestItem>,
    pub undone: bool,
    pub undone_time: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub entries: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RestoreOutcome {
    pub restored: Vec<String>,
    pub warnings: Vec<String>,
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn manifest_path(root: &Path) -> PathBuf {
    root.join(STATE_DIR).join(MANIFEST_FILE)
}

/// Load the manifest, or an empty one if no actions have run yet.
pub fn manifest(root: &Path) -> Result<Manifest> {
    let path = manifest_path(root);
    if !path.exists() {
        return Ok(Manifest {
            version: 1,
            entries: Vec::new(),
        });
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("corrupt {}", path.display()))
}

fn save_manifest(root: &Path, manifest: &Manifest) -> Result<()> {
    let dir = root.join(STATE_DIR);
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let path = manifest_path(root);
    let json = serde_json::to_string_pretty(manifest)?;
    fs::write(&path, json + "\n").with_context(|| format!("cannot write {}", path.display()))
}

/// Normalize and validate a user-supplied path. Returns the repo-relative form.
fn check_rel_path(root: &Path, raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("empty path");
    }
    let p = Path::new(raw);
    if p.is_absolute() {
        // Allow absolute paths only if they live inside the root.
        let abs = p
            .canonicalize()
            .with_context(|| format!("cannot access {raw}"))?;
        let rel = abs
            .strip_prefix(root)
            .map_err(|_| anyhow::anyhow!("{raw} is outside the scanned directory"))?;
        return Ok(rel.to_string_lossy().replace('\\', "/"));
    }
    let mut parts = Vec::new();
    for c in p.components() {
        match c {
            std::path::Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
            std::path::Component::CurDir => {}
            _ => bail!("{raw}: paths must stay inside the scanned directory"),
        }
    }
    if parts.is_empty() {
        bail!("{raw}: not a file path");
    }
    let rel = parts.join("/");
    if rel == STATE_DIR
        || rel.starts_with(&format!("{STATE_DIR}/"))
        || rel == ARCHIVE_DIR
        || rel.starts_with(&format!("{ARCHIVE_DIR}/"))
        || rel == ".git"
        || rel.starts_with(".git/")
    {
        bail!("{raw}: ctx-clean's own state files can't be actioned");
    }
    Ok(rel)
}

/// Agents detected as in use in this repo, based on their marker files.
pub fn detect_agents(root: &Path) -> Vec<AgentKind> {
    let has = |rel: &str| root.join(rel).exists();
    let has_prefix = |prefix: &str| {
        fs::read_dir(root)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .any(|e| e.file_name().to_string_lossy().starts_with(prefix))
            })
            .unwrap_or(false)
    };
    let mut agents = Vec::new();
    if has(".cursor") || has(".cursorrules") || has(".cursorignore") {
        agents.push(AgentKind::Cursor);
    }
    if has(".aiderignore") || has_prefix(".aider") {
        agents.push(AgentKind::Aider);
    }
    if has(".idea") || has(".aiignore") {
        agents.push(AgentKind::JetBrains);
    }
    if has(".gemini") || has("GEMINI.md") || has(".geminiignore") {
        agents.push(AgentKind::Gemini);
    }
    if has(".claude") || has("CLAUDE.md") || has("CLAUDE.local.md") {
        agents.push(AgentKind::Claude);
    }
    if has(".windsurf") || has(".windsurfrules") || has(".codeiumignore") {
        agents.push(AgentKind::Windsurf);
    }
    agents
}

/// The gitignore-style pattern for a path (trailing `/` for directories).
fn ignore_pattern(root: &Path, rel: &str) -> String {
    if root.join(rel).is_dir() {
        format!("{rel}/")
    } else {
        rel.to_string()
    }
}

/// The Claude deny rule for a path.
fn claude_rule(root: &Path, rel: &str) -> String {
    if root.join(rel).is_dir() {
        format!("Read(./{rel}/**)")
    } else {
        format!("Read(./{rel})")
    }
}

/// Plan the ignore action: which lines/rules go where. Pure — touches nothing.
fn plan_ignore(
    root: &Path,
    paths: &[String],
    agents: &[AgentKind],
    claude_target: ClaudeTarget,
    outcome: &mut ActionOutcome,
) -> Vec<ManifestItem> {
    let mut items = Vec::new();
    for agent in agents {
        if let Some(file) = agent.ignore_file() {
            let existing: BTreeSet<String> = fs::read_to_string(root.join(file))
                .map(|t| t.lines().map(|l| l.trim().to_string()).collect())
                .unwrap_or_default();
            let mut added = Vec::new();
            for rel in paths {
                let pat = ignore_pattern(root, rel);
                if existing.contains(&pat) {
                    outcome
                        .warnings
                        .push(format!("{file} already ignores {pat} ({})", agent.label()));
                    continue;
                }
                added.push((pat.clone(), rel.clone()));
            }
            if !added.is_empty() {
                outcome.changes.push(PlannedChange {
                    file: file.to_string(),
                    detail: format!("append {} line(s) for {}", added.len(), agent.label()),
                });
                for (pat, rel) in added {
                    items.push(ManifestItem {
                        path: rel,
                        target: Some(file.to_string()),
                        rule: Some(pat),
                        agent: Some(*agent),
                    });
                }
            }
        } else {
            // Claude: merge Read(...) rules into settings JSON.
            let file = claude_target.file();
            let path = root.join(file);
            let mut settings = match load_settings(&path, outcome) {
                Some(s) => s,
                None => continue,
            };
            let deny = ensure_deny_array(&mut settings, outcome);
            let Some(deny) = deny else { continue };
            let mut added = Vec::new();
            for rel in paths {
                let rule = claude_rule(root, rel);
                if deny.iter().any(|v| v.as_str() == Some(rule.as_str())) {
                    outcome
                        .warnings
                        .push(format!("{file} already denies {rule}"));
                    continue;
                }
                deny.push(serde_json::Value::String(rule.clone()));
                added.push((rule, rel.clone()));
            }
            if !added.is_empty() {
                outcome.changes.push(PlannedChange {
                    file: file.to_string(),
                    detail: format!("add {} deny rule(s) for Claude Code", added.len()),
                });
                for (rule, rel) in added {
                    items.push(ManifestItem {
                        path: rel,
                        target: Some(file.to_string()),
                        rule: Some(rule),
                        agent: Some(AgentKind::Claude),
                    });
                }
            }
        }
    }
    items
}

/// Load a Claude settings file into a JSON object, keeping key order.
/// `Ok(None)` means "do not write this file" (corrupt JSON, non-object, ...).
fn load_settings(path: &Path, outcome: &mut ActionOutcome) -> Option<serde_json::Value> {
    if !path.exists() {
        return Some(serde_json::json!({}));
    }
    match fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    {
        Some(v) if v.is_object() => Some(v),
        Some(_) => {
            outcome.warnings.push(format!(
                "{} is not a JSON object; skipping it (not overwritten)",
                path.display()
            ));
            None
        }
        None => {
            outcome.warnings.push(format!(
                "{} is not valid JSON; skipping it (not overwritten)",
                path.display()
            ));
            None
        }
    }
}

fn ensure_deny_array<'a>(
    settings: &'a mut serde_json::Value,
    outcome: &mut ActionOutcome,
) -> Option<&'a mut Vec<serde_json::Value>> {
    let obj = settings.as_object_mut()?;
    let perms = obj
        .entry("permissions".to_string())
        .or_insert_with(|| serde_json::json!({}));
    if !perms.is_object() {
        outcome
            .warnings
            .push("\"permissions\" is not an object; skipping Claude settings".into());
        return None;
    }
    let deny = perms
        .as_object_mut()?
        .entry("deny".to_string())
        .or_insert_with(|| serde_json::json!([]));
    if !deny.is_array() {
        outcome
            .warnings
            .push("\"permissions.deny\" is not an array; skipping Claude settings".into());
        return None;
    }
    deny.as_array_mut()
}

/// Apply ignore writes: append lines / rewrite the settings file.
fn apply_ignore(root: &Path, items: &[ManifestItem]) -> Result<()> {
    // Group consecutive items per target file.
    let mut by_file: Vec<(&str, Vec<&ManifestItem>)> = Vec::new();
    for item in items {
        let file = item.target.as_deref().unwrap_or_default();
        if let Some(last) = by_file.last_mut()
            && last.0 == file
        {
            last.1.push(item);
            continue;
        }
        by_file.push((file, vec![item]));
    }
    for (file, file_items) in by_file {
        let path = root.join(file);
        if file.ends_with(".json") {
            let mut outcome = ActionOutcome::default();
            let Some(mut settings) = load_settings(&path, &mut outcome) else {
                bail!("{} changed while applying; aborting", path.display());
            };
            let deny = ensure_deny_array(&mut settings, &mut outcome)
                .context("cannot update deny rules")?;
            for item in file_items {
                let rule = item.rule.as_deref().unwrap_or_default();
                if !deny.iter().any(|v| v.as_str() == Some(rule)) {
                    deny.push(serde_json::Value::String(rule.to_string()));
                }
            }
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, serde_json::to_string_pretty(&settings)? + "\n")?;
        } else {
            let mut text = fs::read_to_string(&path).unwrap_or_default();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            if !text.contains(IGNORE_MARKER) {
                text.push_str(IGNORE_MARKER);
                text.push('\n');
            }
            for item in file_items {
                text.push_str(item.rule.as_deref().unwrap_or_default());
                text.push('\n');
            }
            fs::write(&path, text)?;
        }
    }
    Ok(())
}

fn plan_archive(root: &Path, paths: &[String], outcome: &mut ActionOutcome) -> Vec<ManifestItem> {
    let mut items = Vec::new();
    for rel in paths {
        let src = root.join(rel);
        if !src.exists() {
            outcome
                .warnings
                .push(format!("{rel}: no such file; skipped"));
            continue;
        }
        let dest_rel = format!("{ARCHIVE_DIR}/{rel}");
        if root.join(&dest_rel).exists() {
            outcome.warnings.push(format!(
                "{rel}: {dest_rel} already exists; skipped (restore or rename it first)"
            ));
            continue;
        }
        outcome.changes.push(PlannedChange {
            file: rel.clone(),
            detail: format!("move to {dest_rel}"),
        });
        items.push(ManifestItem {
            path: rel.clone(),
            target: Some(dest_rel),
            rule: None,
            agent: None,
        });
    }
    items
}

/// Make sure `.gitignore` excludes ctx-clean's state dirs.
fn plan_gitignore(root: &Path, outcome: &mut ActionOutcome) {
    let path = root.join(".gitignore");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let existing: BTreeSet<&str> = text.lines().map(str::trim).collect();
    let wanted = [format!("{ARCHIVE_DIR}/"), format!("{STATE_DIR}/")];
    let missing: Vec<&str> = wanted
        .iter()
        .map(|s| s.as_str())
        .filter(|l| !existing.contains(l))
        .collect();
    if !missing.is_empty() {
        outcome.changes.push(PlannedChange {
            file: ".gitignore".to_string(),
            detail: format!("append {}", missing.join(", ")),
        });
    }
}

fn apply_archive(root: &Path, items: &[ManifestItem], outcome: &mut ActionOutcome) -> Result<()> {
    for item in items {
        let src = root.join(&item.path);
        let dest = root.join(item.target.as_deref().unwrap_or_default());
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&src, &dest)
            .with_context(|| format!("cannot move {} to {}", item.path, dest.display()))?;
    }
    // Ensure .gitignore covers the state dirs.
    let path = root.join(".gitignore");
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    let existing: BTreeSet<String> = text.lines().map(|l| l.trim().to_string()).collect();
    let mut changed = false;
    for line in [format!("{ARCHIVE_DIR}/"), format!("{STATE_DIR}/")] {
        if !existing.contains(&line) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&line);
            text.push('\n');
            changed = true;
        }
    }
    if changed {
        fs::write(&path, text)?;
    }
    let _ = outcome;
    Ok(())
}

fn plan_trash(root: &Path, paths: &[String], outcome: &mut ActionOutcome) -> Vec<ManifestItem> {
    let mut items = Vec::new();
    for rel in paths {
        if !root.join(rel).exists() {
            outcome
                .warnings
                .push(format!("{rel}: no such file; skipped"));
            continue;
        }
        outcome.changes.push(PlannedChange {
            file: rel.clone(),
            detail: "move to OS trash".to_string(),
        });
        items.push(ManifestItem {
            path: rel.clone(),
            target: None,
            rule: None,
            agent: None,
        });
    }
    items
}

fn apply_trash(root: &Path, items: &[ManifestItem], outcome: &mut ActionOutcome) {
    for item in items {
        let path = root.join(&item.path);
        if let Err(e) = trash::delete(&path) {
            outcome
                .warnings
                .push(format!("{}: cannot move to trash: {e}", item.path));
        }
    }
}

/// Plan or apply an action. With `dry_run`, returns the change list and touches nothing.
pub fn run_action(root: &Path, req: &ActionRequest) -> Result<ActionOutcome> {
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot access {}", root.display()))?;
    if req.paths.is_empty() {
        bail!("no paths given");
    }
    let config = crate::config::Config::load(&root)?;
    let mut paths = Vec::new();
    for raw in &req.paths {
        let rel = check_rel_path(&root, raw)?;
        if config.protects(&rel)
            || config.protects(&format!("{rel}/"))
            || (root.join(&rel).is_dir() && !config.protected_patterns.is_empty())
        {
            bail!("{rel}: protected by repository configuration");
        }
        if !paths.contains(&rel) {
            paths.push(rel);
        }
    }
    if req.action != ActionKind::Ignore {
        for rel in &paths {
            if !root.join(rel).exists() {
                bail!("{rel}: no such file or directory");
            }
        }
    }

    let mut outcome = ActionOutcome {
        dry_run: req.dry_run,
        ..Default::default()
    };

    let items = match req.action {
        ActionKind::Ignore => {
            let agents = match &req.agents {
                Some(a) => a.clone(),
                None => config
                    .agents
                    .clone()
                    .unwrap_or_else(|| detect_agents(&root)),
            };
            if agents.is_empty() {
                outcome.warnings.push(
                    "no agent tooling detected; nothing written. \
                     Pass explicit agents (--agent) to write ignore files anyway."
                        .to_string(),
                );
            }
            plan_ignore(&root, &paths, &agents, req.claude_target, &mut outcome)
        }
        ActionKind::Archive => {
            plan_gitignore(&root, &mut outcome);
            plan_archive(&root, &paths, &mut outcome)
        }
        ActionKind::Trash => plan_trash(&root, &paths, &mut outcome),
    };

    if req.dry_run || items.is_empty() {
        if items.is_empty() && outcome.changes.is_empty() {
            outcome.warnings.push("nothing to do".to_string());
        }
        return Ok(outcome);
    }

    match req.action {
        ActionKind::Ignore => apply_ignore(&root, &items)?,
        ActionKind::Archive => apply_archive(&root, &items, &mut outcome)?,
        ActionKind::Trash => apply_trash(&root, &items, &mut outcome),
    }

    // Record in the manifest only the items that actually changed.
    let applied: Vec<ManifestItem> = if req.action == ActionKind::Trash {
        // Drop items trash::delete failed on.
        items
            .into_iter()
            .filter(|i| !root.join(&i.path).exists())
            .collect()
    } else {
        items
    };
    if applied.is_empty() {
        return Ok(outcome);
    }
    let mut m = manifest(&root)?;
    let id = format!(
        "m{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    m.entries.push(ManifestEntry {
        id: id.clone(),
        time: unix_now(),
        action: req.action,
        items: applied,
        undone: false,
        undone_time: None,
    });
    save_manifest(&root, &m)?;
    outcome.entry_id = Some(id);
    Ok(outcome)
}

/// List manifest entries (id, time, action, items, undone).
pub fn list_manifest(root: &Path) -> Result<Manifest> {
    manifest(
        &root
            .canonicalize()
            .with_context(|| format!("cannot access {}", root.display()))?,
    )
}

/// Undo an action entry (all remaining entries when `id` is `None`).
pub fn restore(root: &Path, id: Option<&str>) -> Result<RestoreOutcome> {
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot access {}", root.display()))?;
    let mut m = manifest(&root)?;
    let mut outcome = RestoreOutcome::default();

    let targets: Vec<usize> = match id {
        Some(id) => {
            let idx = m
                .entries
                .iter()
                .position(|e| e.id == id || e.id.starts_with(id))
                .with_context(|| format!("no manifest entry matching {id}"))?;
            vec![idx]
        }
        None => (0..m.entries.len())
            .filter(|&i| !m.entries[i].undone)
            .collect(),
    };
    if targets.is_empty() {
        outcome.warnings.push("nothing to restore".to_string());
        return Ok(outcome);
    }

    for idx in targets {
        if m.entries[idx].undone {
            outcome
                .warnings
                .push(format!("entry {} already undone", m.entries[idx].id));
            continue;
        }
        let entry = m.entries[idx].clone();
        match entry.action {
            ActionKind::Ignore => restore_ignore(&root, &entry, &mut outcome),
            ActionKind::Archive => restore_archive(&root, &entry, &mut outcome),
            ActionKind::Trash => restore_trash(&root, &entry, &mut outcome),
        }
        m.entries[idx].undone = true;
        m.entries[idx].undone_time = Some(unix_now());
    }
    save_manifest(&root, &m)?;
    Ok(outcome)
}

fn restore_ignore(root: &Path, entry: &ManifestEntry, outcome: &mut RestoreOutcome) {
    // Group items per target file.
    let mut by_file: Vec<(String, Vec<&ManifestItem>)> = Vec::new();
    for item in &entry.items {
        let file = item.target.clone().unwrap_or_default();
        if let Some(last) = by_file.last_mut()
            && last.0 == file
        {
            last.1.push(item);
            continue;
        }
        by_file.push((file, vec![item]));
    }
    for (file, items) in by_file {
        let path = root.join(&file);
        if !path.exists() {
            outcome
                .warnings
                .push(format!("{file}: gone; can't remove its ctx-clean rules"));
            continue;
        }
        if file.ends_with(".json") {
            match fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            {
                Some(mut settings) if settings.is_object() => {
                    let rules: BTreeSet<&str> =
                        items.iter().filter_map(|i| i.rule.as_deref()).collect();
                    if let Some(deny) = settings
                        .get_mut("permissions")
                        .and_then(|p| p.get_mut("deny"))
                        .and_then(|d| d.as_array_mut())
                    {
                        deny.retain(|v| v.as_str().is_none_or(|s| !rules.contains(s)));
                    }
                    match fs::write(
                        &path,
                        serde_json::to_string_pretty(&settings).unwrap_or_default() + "\n",
                    ) {
                        Ok(()) => outcome
                            .restored
                            .push(format!("{file}: removed {} deny rule(s)", items.len())),
                        Err(e) => outcome.warnings.push(format!("{file}: cannot write: {e}")),
                    }
                }
                _ => outcome
                    .warnings
                    .push(format!("{file}: not valid JSON; left unchanged")),
            }
        } else {
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let rules: BTreeSet<&str> =
                        items.iter().filter_map(|i| i.rule.as_deref()).collect();
                    let kept: Vec<&str> =
                        text.lines().filter(|l| !rules.contains(l.trim())).collect();
                    // If only our marker remains, we created the file — remove it.
                    if kept
                        .iter()
                        .all(|l| l.trim().is_empty() || l.trim() == IGNORE_MARKER)
                    {
                        match fs::remove_file(&path) {
                            Ok(()) => {
                                outcome.restored.push(format!("{file}: removed"));
                            }
                            Err(e) => outcome.warnings.push(format!("{file}: cannot remove: {e}")),
                        }
                        continue;
                    }
                    let mut new_text = kept.join("\n");
                    if !new_text.is_empty() {
                        new_text.push('\n');
                    }
                    match fs::write(&path, new_text) {
                        Ok(()) => outcome
                            .restored
                            .push(format!("{file}: removed {} line(s)", items.len())),
                        Err(e) => outcome.warnings.push(format!("{file}: cannot write: {e}")),
                    }
                }
                Err(e) => outcome.warnings.push(format!("{file}: cannot read: {e}")),
            }
        }
    }
}

fn restore_archive(root: &Path, entry: &ManifestEntry, outcome: &mut RestoreOutcome) {
    for item in &entry.items {
        let src = root.join(item.target.as_deref().unwrap_or_default());
        let dest = root.join(&item.path);
        if !src.exists() {
            outcome
                .warnings
                .push(format!("{}: archived copy is gone", item.path));
            continue;
        }
        if dest.exists() {
            outcome.warnings.push(format!(
                "{}: a file already exists there; not overwritten",
                item.path
            ));
            continue;
        }
        let result = (|| -> Result<()> {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&src, &dest)?;
            Ok(())
        })();
        match result {
            Ok(()) => outcome
                .restored
                .push(format!("{}: moved back from archive", item.path)),
            Err(e) => outcome.warnings.push(format!("{}: {e:#}", item.path)),
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]
fn restore_trash(root: &Path, entry: &ManifestEntry, outcome: &mut RestoreOutcome) {
    let Ok(trashed) = trash::os_limited::list() else {
        outcome
            .warnings
            .push("cannot list the OS trash; restore the files manually".to_string());
        return;
    };
    for item in &entry.items {
        let wanted = root.join(&item.path);
        let found: Vec<_> = trashed
            .iter()
            .filter(|t| t.original_path() == wanted)
            .cloned()
            .collect();
        if found.is_empty() {
            outcome.warnings.push(format!(
                "{}: not found in the OS trash; restore it manually",
                item.path
            ));
            continue;
        }
        match trash::os_limited::restore_all(found) {
            Ok(()) => outcome
                .restored
                .push(format!("{}: restored from trash", item.path)),
            Err(e) => outcome
                .warnings
                .push(format!("{}: trash restore failed: {e}", item.path)),
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "freebsd")))]
fn restore_trash(_root: &Path, entry: &ManifestEntry, outcome: &mut RestoreOutcome) {
    for item in &entry.items {
        outcome.warnings.push(format!(
            "{}: automatic trash restore isn't supported on this OS; restore it from the Trash manually",
            item.path
        ));
    }
}
