//! Serializable report types shared by every front-end (CLI, web UI, TUI).

use std::collections::BTreeMap;

use serde::Serialize;

/// Broad category of a file, used for the "tokens by kind" breakdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// Files coding agents load as instructions (`CLAUDE.md`, `.cursor/rules/*`, ...).
    AgentInstruction,
    Code,
    Test,
    Docs,
    Config,
    Lockfile,
    Data,
    /// Build output, caches, vendored dependencies.
    Build,
    Other,
}

impl FileKind {
    pub const ALL: [FileKind; 9] = [
        FileKind::AgentInstruction,
        FileKind::Code,
        FileKind::Test,
        FileKind::Docs,
        FileKind::Config,
        FileKind::Lockfile,
        FileKind::Data,
        FileKind::Build,
        FileKind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FileKind::AgentInstruction => "agent instructions",
            FileKind::Code => "code",
            FileKind::Test => "tests",
            FileKind::Docs => "docs",
            FileKind::Config => "config",
            FileKind::Lockfile => "lockfiles",
            FileKind::Data => "data",
            FileKind::Build => "build/cache",
            FileKind::Other => "other",
        }
    }
}

/// Git metadata for a single file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileGit {
    pub tracked: bool,
    /// Unix timestamp of the last commit that touched the file, if within the scanned history.
    pub last_commit_time: Option<i64>,
    /// Number of commits made after the last commit that touched the file.
    pub commits_since: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileRecord {
    /// Path relative to the scan root, always with `/` separators.
    pub path: String,
    pub kind: FileKind,
    pub bytes: u64,
    pub tokens: u64,
    /// Loaded by an agent on every turn/session (root instruction files, always-apply rules).
    pub always_loaded: bool,
    pub git: Option<FileGit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitSummary {
    pub total_commits: u32,
    pub head_commit_time: Option<i64>,
    /// True when history was longer than the scan limit; older files then have no commit data.
    pub history_truncated: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Totals {
    pub files: u64,
    pub bytes: u64,
    pub tokens: u64,
    pub always_loaded_tokens: u64,
    pub skipped_binary: u64,
    pub skipped_unreadable: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct KindSummary {
    pub kind: FileKind,
    pub files: u64,
    pub tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub tool_version: String,
    pub root: String,
    /// Unix timestamp of when the scan ran.
    pub generated_at: i64,
    pub token_estimator: String,
    pub git: Option<GitSummary>,
    pub totals: Totals,
    /// Non-empty kinds, sorted by tokens descending.
    pub by_kind: Vec<KindSummary>,
    /// All scanned text files, sorted by path.
    pub files: Vec<FileRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirSummary {
    pub path: String,
    pub files: u64,
    pub tokens: u64,
}

impl Report {
    /// Files sorted by tokens descending.
    pub fn top_files(&self, n: usize) -> Vec<&FileRecord> {
        let mut files: Vec<_> = self.files.iter().collect();
        files.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.path.cmp(&b.path)));
        files.truncate(n);
        files
    }

    /// Token totals grouped by top-level directory (files in the root are grouped as `.`),
    /// sorted by tokens descending.
    pub fn top_level_dirs(&self) -> Vec<DirSummary> {
        let mut map: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for f in &self.files {
            let dir = match f.path.split_once('/') {
                Some((first, _)) => format!("{first}/"),
                None => ".".to_string(),
            };
            let entry = map.entry(dir).or_default();
            entry.0 += 1;
            entry.1 += f.tokens;
        }
        let mut dirs: Vec<DirSummary> = map
            .into_iter()
            .map(|(path, (files, tokens))| DirSummary {
                path,
                files,
                tokens,
            })
            .collect();
        dirs.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.path.cmp(&b.path)));
        dirs
    }
}
