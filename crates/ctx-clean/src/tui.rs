use std::collections::BTreeSet;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ctx_clean_core::{
    ActionKind, ActionRequest, ClaudeTarget, Report, ScanOptions, Tier, actions, scan,
};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Findings,
    Files,
    Deps,
    Drift,
    History,
}

impl View {
    fn next(self) -> Self {
        match self {
            Self::Findings => Self::Files,
            Self::Files => Self::Deps,
            Self::Deps => Self::Drift,
            Self::Drift => Self::History,
            Self::History => Self::Findings,
        }
    }
}

enum Pending {
    Action(ActionRequest),
    Restore(String),
}

struct Preview {
    pending: Pending,
    text: String,
    scroll: u16,
    applicable: bool,
}

struct App {
    root: PathBuf,
    options: ScanOptions,
    report: Report,
    history: actions::Manifest,
    view: View,
    cursor: usize,
    selected: BTreeSet<String>,
    claude: ClaudeTarget,
    preview: Option<Preview>,
    status: String,
    detail_scroll: u16,
}

fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl App {
    fn new(root: &Path, options: ScanOptions) -> Result<Self> {
        let root = root.canonicalize()?;
        let report = scan(&root, &options)?;
        let history = actions::manifest(&root)?;
        Ok(Self {
            root,
            options,
            report,
            history,
            view: View::Findings,
            cursor: 0,
            selected: BTreeSet::new(),
            claude: ClaudeTarget::Local,
            preview: None,
            status: "Ready. Actions require a preview and explicit confirmation.".into(),
            detail_scroll: 0,
        })
    }

    fn files(&self) -> Vec<&ctx_clean_core::FileRecord> {
        self.report.findings(if self.view == View::Findings {
            Tier::Review
        } else {
            Tier::Healthy
        })
    }

    fn len(&self) -> usize {
        match self.view {
            View::Findings | View::Files => self.files().len(),
            View::Deps => self.report.deps.len(),
            View::Drift => self.report.drift.len(),
            View::History => self.history.entries.len(),
        }
    }

    fn refresh(&mut self) -> Result<()> {
        self.selected.clear();
        self.history = actions::manifest(&self.root)?;
        self.report = scan(&self.root, &self.options)?;
        self.cursor = self.cursor.min(self.len().saturating_sub(1));
        self.detail_scroll = 0;
        Ok(())
    }

    fn toggle(&mut self) {
        if !matches!(self.view, View::Findings | View::Files) {
            return;
        }
        let Some(file) = self.files().get(self.cursor).copied() else {
            return;
        };
        if let Some(reason) = &file.protected {
            self.status = format!("Protected: {reason}");
            return;
        }
        let path = file.path.clone();
        if !self.selected.remove(&path) {
            self.selected.insert(path);
        }
    }

    fn preview_action(&mut self, action: ActionKind) -> Result<()> {
        if !matches!(self.view, View::Findings | View::Files) {
            bail!("Select files in Findings or Files first");
        }
        if self.selected.is_empty() {
            bail!("Press Space to select files first");
        }
        let request = ActionRequest {
            action,
            paths: self.selected.iter().cloned().collect(),
            agents: None,
            claude_target: self.claude,
            dry_run: true,
        };
        let outcome = actions::run_action(&self.root, &request)?;
        let mut text = format!(
            "{} {} selected file(s)\nClaude target: {:?}\n\nTargets:\n{}\n\nChanges:\n",
            action.label(),
            request.paths.len(),
            self.claude,
            request.paths.join("\n")
        );
        for change in &outcome.changes {
            text.push_str(&format!("{}: {}\n", change.file, change.detail));
        }
        for warning in outcome.warnings {
            text.push_str(&format!("Warning: {warning}\n"));
        }
        self.preview = Some(Preview {
            pending: Pending::Action(request),
            text,
            scroll: 0,
            applicable: !outcome.changes.is_empty(),
        });
        Ok(())
    }

    fn preview_restore(&mut self) -> Result<()> {
        if self.view != View::History {
            bail!("Open History (Tab) to restore an entry");
        }
        let Some(entry) = self.history.entries.iter().rev().nth(self.cursor) else {
            return Ok(());
        };
        if entry.undone {
            bail!("This entry is already restored");
        }
        let mut text = format!(
            "Restore {} ({})\n\nAffected paths:\n",
            entry.id,
            entry.action.label()
        );
        for item in &entry.items {
            text.push_str(&format!(
                "{} -> {}\n",
                item.path,
                item.target.as_deref().unwrap_or("OS trash")
            ));
        }
        text.push_str("\nRestore uses the shared safety checks and refuses conflicting destinations.\nTrash restore may require manual restoration on macOS.");
        self.preview = Some(Preview {
            pending: Pending::Restore(entry.id.clone()),
            text,
            scroll: 0,
            applicable: true,
        });
        Ok(())
    }

    fn apply(&mut self) -> Result<()> {
        let Some(preview) = self.preview.take() else {
            return Ok(());
        };
        if !preview.applicable {
            self.status = "No changes to apply.".into();
            return Ok(());
        }
        let result = match preview.pending {
            Pending::Action(mut request) => {
                request.dry_run = false;
                actions::run_action(&self.root, &request).map(|o| {
                    format!(
                        "Applied {} change(s). {}",
                        o.changes.len(),
                        o.warnings.join("; ")
                    )
                })
            }
            Pending::Restore(id) => actions::restore(&self.root, Some(&id)).map(|o| {
                format!(
                    "Restored {} entry(s). {}",
                    o.restored.len(),
                    o.warnings.join("; ")
                )
            }),
        };
        let refreshed = self.refresh();
        self.status = result?;
        refreshed?;
        Ok(())
    }

    fn key(&mut self, key: KeyEvent) -> Result<bool> {
        if key.kind != KeyEventKind::Press {
            return Ok(false);
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(true);
        }
        if let Some(preview) = self.preview.as_mut() {
            match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => self.preview = None,
                KeyCode::Char('y') => self.apply()?,
                KeyCode::Down | KeyCode::Char('j') => {
                    preview.scroll = preview.scroll.saturating_add(1)
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    preview.scroll = preview.scroll.saturating_sub(1)
                }
                KeyCode::PageDown => preview.scroll = preview.scroll.saturating_add(10),
                KeyCode::PageUp => preview.scroll = preview.scroll.saturating_sub(10),
                _ => {}
            }
            return Ok(false);
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(true),
            KeyCode::Tab => {
                self.view = self.view.next();
                self.cursor = 0;
                self.detail_scroll = 0;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.cursor = (self.cursor + 1).min(self.len().saturating_sub(1));
                self.detail_scroll = 0;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.cursor = self.cursor.saturating_sub(1);
                self.detail_scroll = 0;
            }
            KeyCode::PageDown => self.detail_scroll = self.detail_scroll.saturating_add(10),
            KeyCode::PageUp => self.detail_scroll = self.detail_scroll.saturating_sub(10),
            KeyCode::Char(' ') => self.toggle(),
            KeyCode::Char('i') => self.preview_action(ActionKind::Ignore)?,
            KeyCode::Char('a') => self.preview_action(ActionKind::Archive)?,
            KeyCode::Char('t') => self.preview_action(ActionKind::Trash)?,
            KeyCode::Char('u') => self.preview_restore()?,
            KeyCode::Char('r') => {
                self.refresh()?;
                self.status = "Rescanned.".into();
            }
            KeyCode::Char('c') => {
                self.claude = match self.claude {
                    ClaudeTarget::Local => ClaudeTarget::Shared,
                    ClaudeTarget::Shared => ClaudeTarget::Local,
                };
            }
            _ => {}
        }
        Ok(false)
    }

    fn details(&self) -> String {
        match self.view {
            View::Findings | View::Files => {
                let files = self.files();
                let Some(file) = files.get(self.cursor) else {
                    return "No files in this view.".into();
                };
                let mut text = format!(
                    "{}\n{} | score {} | ~{} tokens\nKind: {}\n",
                    file.path,
                    file.tier.label(),
                    file.score,
                    file.tokens,
                    file.kind.label()
                );
                if let Some(reason) = &file.protected {
                    text.push_str(&format!("Protected: {reason}\n"));
                }
                text.push_str("\nScoring receipt:\n");
                for line in &file.receipt {
                    text.push_str(&format!(
                        "{:+} {}\n{}\n\n",
                        line.points, line.rule, line.reason
                    ));
                }
                text
            }
            View::Deps => self
                .report
                .deps
                .get(self.cursor)
                .map(|d| {
                    let mut text = format!("{}\n{}\n\n{}", d.package, d.rule, d.message);
                    if let Some(m) = &d.manifest {
                        text.push_str(&format!("\nManifest: {m}"));
                    }
                    if !d.imported_by.is_empty() {
                        text.push_str("\n\nImported by:\n");
                        for f in &d.imported_by {
                            text.push_str(&format!("{f}\n"));
                        }
                    }
                    text.push_str(
                        "\nAdvisory only — config-driven plugins and script-invoked tools may appear unused.",
                    );
                    text
                })
                .unwrap_or_else(|| {
                    "No dependency findings.\n\nUndeclared imports and declared-but-unimported packages are checked offline against the repo's own manifests.".into()
                }),
            View::Drift => self
                .report
                .drift
                .get(self.cursor)
                .map(|d| {
                    format!(
                        "{}:{}\n{}\n\n{}",
                        d.path,
                        d.line.unwrap_or(1),
                        d.rule,
                        d.message
                    )
                })
                .unwrap_or_else(|| "No context drift findings.".into()),
            View::History => self
                .history
                .entries
                .iter()
                .rev()
                .nth(self.cursor)
                .map(|e| {
                    let mut text = format!(
                        "{}\n{} | unix time {} | restored: {}\n",
                        e.id,
                        e.action.label(),
                        e.time,
                        e.undone
                    );
                    for item in &e.items {
                        text.push_str(&format!(
                            "\n{}\nTarget: {}\n",
                            item.path,
                            item.target.as_deref().unwrap_or("OS trash")
                        ));
                    }
                    text
                })
                .unwrap_or_else(|| "No action history.".into()),
        }
    }

    fn draw(&self, frame: &mut Frame) {
        let areas = Layout::vertical([
            Constraint::Length(4),
            Constraint::Min(4),
            Constraint::Length(4),
        ])
        .split(frame.area());
        let header = format!(
            "ctx-clean | {}\n{} files | ~{} tokens | always-loaded ~{} | selected {} | Claude {:?}\n{}Findings  {}Files  {}Deps  {}Drift  {}History",
            clean(&self.report.root),
            self.report.totals.files,
            self.report.totals.tokens,
            self.report.totals.always_loaded_tokens,
            self.selected.len(),
            self.claude,
            if self.view == View::Findings {
                ">"
            } else {
                " "
            },
            if self.view == View::Files { ">" } else { " " },
            if self.view == View::Deps { ">" } else { " " },
            if self.view == View::Drift { ">" } else { " " },
            if self.view == View::History { ">" } else { " " }
        );
        frame.render_widget(
            Paragraph::new(header).style(Style::default().fg(Color::Cyan)),
            areas[0],
        );
        if let Some(preview) = &self.preview {
            let text = preview
                .text
                .lines()
                .map(clean)
                .collect::<Vec<_>>()
                .join("\n");
            frame.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: false })
                    .scroll((preview.scroll, 0))
                    .block(
                        Block::default().borders(Borders::ALL).title(
                            "Preview only | y apply | n/Esc cancel | arrows/PgUp/PgDn scroll",
                        ),
                    ),
                areas[1],
            );
        } else {
            let panes = Layout::default()
                .direction(if areas[1].width < 90 {
                    Direction::Vertical
                } else {
                    Direction::Horizontal
                })
                .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
                .split(areas[1]);
            let rows: Vec<ListItem> = match self.view {
                View::Findings | View::Files => self
                    .files()
                    .iter()
                    .map(|f| {
                        ListItem::new(clean(&format!(
                            "[{}] {:3} ~{} {}{}",
                            if self.selected.contains(&f.path) {
                                "x"
                            } else {
                                " "
                            },
                            f.score,
                            f.tokens,
                            f.path,
                            if f.protected.is_some() {
                                " (protected)"
                            } else {
                                ""
                            }
                        )))
                    })
                    .collect(),
                View::Deps => self
                    .report
                    .deps
                    .iter()
                    .map(|d| ListItem::new(clean(&format!("{} {}", d.rule, d.package))))
                    .collect(),
                View::Drift => self
                    .report
                    .drift
                    .iter()
                    .map(|d| {
                        ListItem::new(clean(&format!(
                            "{}:{} {}",
                            d.path,
                            d.line.unwrap_or(1),
                            d.rule
                        )))
                    })
                    .collect(),
                View::History => self
                    .history
                    .entries
                    .iter()
                    .rev()
                    .map(|e| {
                        ListItem::new(clean(&format!(
                            "{} {}{}",
                            e.action.label(),
                            e.id,
                            if e.undone { " (restored)" } else { "" }
                        )))
                    })
                    .collect(),
            };
            let mut state = ListState::default().with_selected(if rows.is_empty() {
                None
            } else {
                Some(self.cursor)
            });
            frame.render_stateful_widget(
                List::new(rows)
                    .block(Block::default().borders(Borders::ALL).title("Entries"))
                    .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan))
                    .highlight_symbol("> "),
                panes[0],
                &mut state,
            );
            let details = self
                .details()
                .lines()
                .map(clean)
                .collect::<Vec<_>>()
                .join("\n");
            frame.render_widget(
                Paragraph::new(details)
                    .wrap(Wrap { trim: false })
                    .scroll((self.detail_scroll, 0))
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title("Details | PgUp/PgDn scroll"),
                    ),
                panes[1],
            );
        }
        frame.render_widget(Paragraph::new(format!("Tab view | arrows/j/k navigate | Space select | i ignore | a archive | t trash\nu restore (History) | c Claude local/shared | r rescan | q quit\n{}", clean(&self.status))).wrap(Wrap { trim: false }), areas[2]);
    }
}

pub fn run(root: &Path, options: ScanOptions) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        bail!("tui requires an interactive terminal; use scan/check for piped output");
    }
    let mut app = App::new(root, options)?;
    let mut terminal = ratatui::try_init()?;
    let result = (|| -> Result<()> {
        loop {
            terminal.draw(|frame| app.draw(frame))?;
            if let Event::Key(key) = event::read()? {
                match app.key(key) {
                    Ok(true) => break,
                    Ok(false) => {}
                    Err(error) => app.status = format!("Error: {error:#}"),
                }
            }
        }
        Ok(())
    })();
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn app() -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("scratch.md"), "old plan").unwrap();
        std::fs::write(root.path().join(".env"), "EXAMPLE=value").unwrap();
        let mut app = App::new(root.path(), ScanOptions::default()).unwrap();
        app.view = View::Files;
        (root, app)
    }

    fn press(app: &mut App, code: KeyCode) {
        assert!(!app.key(KeyEvent::new(code, KeyModifiers::NONE)).unwrap());
    }

    #[test]
    fn preview_cancel_and_confirm_archive() {
        let (root, mut app) = app();
        app.selected.insert("scratch.md".into());
        press(&mut app, KeyCode::Char('a'));
        assert!(app.preview.is_some());
        assert!(root.path().join("scratch.md").exists());
        press(&mut app, KeyCode::Enter);
        assert!(root.path().join("scratch.md").exists());
        press(&mut app, KeyCode::Esc);
        assert!(app.preview.is_none());
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Char('y'));
        assert!(!root.path().join("scratch.md").exists());
        assert!(app.selected.is_empty());
        app.view = View::History;
        app.cursor = 0;
        press(&mut app, KeyCode::Char('u'));
        assert!(!root.path().join("scratch.md").exists());
        press(&mut app, KeyCode::Char('y'));
        assert!(root.path().join("scratch.md").exists());
    }

    #[test]
    fn ignore_preview_uses_local_settings_and_repeated_keys_do_not_apply() {
        let (root, mut app) = app();
        std::fs::create_dir(root.path().join(".claude")).unwrap();
        app.selected.insert("scratch.md".into());
        press(&mut app, KeyCode::Char('i'));
        let preview = app.preview.as_ref().unwrap();
        assert!(preview.text.contains(".claude/settings.local.json"));
        assert!(!root.path().join(".claude/settings.local.json").exists());
        let mut repeat = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE);
        repeat.kind = KeyEventKind::Repeat;
        assert!(!app.key(repeat).unwrap());
        assert!(!root.path().join(".claude/settings.local.json").exists());
        press(&mut app, KeyCode::Char('y'));
        assert!(root.path().join(".claude/settings.local.json").exists());
        assert!(!root.path().join(".claude/settings.json").exists());
    }

    #[test]
    fn no_agent_preview_cannot_apply_and_rescan_clears_selection() {
        let (root, mut app) = app();
        app.selected.insert("scratch.md".into());
        press(&mut app, KeyCode::Char('i'));
        assert!(!app.preview.as_ref().unwrap().applicable);
        press(&mut app, KeyCode::Char('y'));
        assert!(!root.path().join(".ctx-clean").exists());
        press(&mut app, KeyCode::Char('r'));
        assert!(app.selected.is_empty());
    }

    #[test]
    fn protected_files_cannot_be_selected() {
        let (_root, mut app) = app();
        app.cursor = app.files().iter().position(|f| f.path == ".env").unwrap();
        press(&mut app, KeyCode::Char(' '));
        assert!(app.selected.is_empty());
        assert!(app.status.starts_with("Protected:"));
    }

    #[test]
    fn navigation_and_empty_views_are_safe() {
        let (_root, mut app) = app();
        app.view = View::History;
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.cursor, 0);
        assert!(app.preview.is_none());
        press(&mut app, KeyCode::Tab);
        assert!(app.view == View::Findings);
        assert!(app.preview_action(ActionKind::Trash).is_err());
        press(&mut app, KeyCode::Char('c'));
        assert_eq!(app.claude, ClaudeTarget::Shared);
    }

    #[test]
    fn renders_all_views_and_preview_at_multiple_sizes() {
        let (_root, mut app) = app();
        for (width, height) in [(120, 30), (60, 20), (10, 5)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            for view in [
                View::Findings,
                View::Files,
                View::Deps,
                View::Drift,
                View::History,
            ] {
                app.view = view;
                terminal.draw(|frame| app.draw(frame)).unwrap();
            }
            app.view = View::Files;
            app.selected.insert("scratch.md".into());
            app.preview_action(ActionKind::Archive).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            app.preview = None;
        }
    }

    #[test]
    fn strips_terminal_controls_from_repo_text() {
        assert!(!clean("file\u{1b}[31m\nname").contains('\u{1b}'));
    }
}
