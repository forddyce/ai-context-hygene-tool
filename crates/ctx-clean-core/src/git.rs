//! Git metadata collected in a single history pass using the `git` CLI.
//!
//! Shelling out avoids linking libgit2/OpenSSL (simpler cross-platform builds) and is
//! fast: one `ls-files` and one `log --name-only` call regardless of repo size.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use crate::model::{FileGit, GitSummary};

/// Maximum number of commits read from history. Files last touched before this window
/// are reported as tracked with no commit data.
pub const MAX_COMMITS: u32 = 20_000;

#[derive(Debug, Default)]
pub struct GitInfo {
    pub summary: Option<GitSummary>,
    tracked: HashSet<String>,
    /// path -> (last commit time, commits since)
    last_touched: HashMap<String, (i64, u32)>,
}

impl GitInfo {
    /// Collect git metadata for `root`. Returns `None` if `root` is not inside a git work
    /// tree or `git` is not installed.
    pub fn collect(root: &Path) -> Option<GitInfo> {
        let inside = git(root, &["rev-parse", "--is-inside-work-tree"])?;
        if inside.trim_ascii() != b"true" {
            return None;
        }

        let tracked = git(root, &["ls-files", "-z"])
            .map(|out| split_nul(&out).map(str::to_string).collect())
            .unwrap_or_default();

        let max = format!("--max-count={MAX_COMMITS}");
        // Fails on a repo with no commits yet; treat that as empty history.
        let log = git(
            root,
            &[
                "log",
                &max,
                "--relative",
                "--no-renames",
                "--name-only",
                "-z",
                "--format=%x1e%ct",
            ],
        )
        .unwrap_or_default();
        let (summary, last_touched) = parse_log(&log);

        Some(GitInfo {
            summary: Some(summary),
            tracked,
            last_touched,
        })
    }

    pub fn file(&self, path: &str) -> FileGit {
        let last = self.last_touched.get(path);
        FileGit {
            tracked: self.tracked.contains(path),
            last_commit_time: last.map(|l| l.0),
            commits_since: last.map(|l| l.1),
        }
    }
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn split_nul(bytes: &[u8]) -> impl Iterator<Item = &str> {
    bytes
        .split(|b| *b == 0)
        .filter_map(|s| std::str::from_utf8(s).ok())
        .filter(|s| !s.is_empty())
}

/// Parse `git log --name-only -z --format=%x1e%ct` output (newest commit first).
///
/// Each record is `\x1e<unix time>\0` followed by an optional `\n` and NUL-terminated paths.
fn parse_log(out: &[u8]) -> (GitSummary, HashMap<String, (i64, u32)>) {
    let mut last_touched = HashMap::new();
    let mut head_commit_time = None;
    let mut total: u32 = 0;

    for record in out.split(|b| *b == 0x1e).filter(|r| !r.is_empty()) {
        let mut parts = split_nul(record);
        let Some(time) = parts.next().and_then(|t| t.trim().parse::<i64>().ok()) else {
            continue;
        };
        head_commit_time.get_or_insert(time);
        for path in parts {
            let path = path.trim_start_matches('\n');
            if !path.is_empty() {
                last_touched
                    .entry(path.to_string())
                    .or_insert((time, total));
            }
        }
        total += 1;
    }

    let summary = GitSummary {
        total_commits: total,
        head_commit_time,
        history_truncated: total >= MAX_COMMITS,
    };
    (summary, last_touched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_log_records() {
        let out = b"\x1e300\0\nc.txt\0\x1e200\0\x1e100\0\nc.txt\0sub/a b.txt\0";
        let (summary, last) = parse_log(out);
        assert_eq!(summary.total_commits, 3);
        assert_eq!(summary.head_commit_time, Some(300));
        assert_eq!(last["c.txt"], (300, 0));
        assert_eq!(last["sub/a b.txt"], (100, 2));
    }

    #[test]
    fn empty_log() {
        let (summary, last) = parse_log(b"");
        assert_eq!(summary.total_commits, 0);
        assert_eq!(summary.head_commit_time, None);
        assert!(last.is_empty());
    }
}
