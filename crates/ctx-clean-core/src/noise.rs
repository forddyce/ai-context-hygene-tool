//! Noise scoring: applies the rules in [`crate::rules`] to every scanned file and writes
//! the score, tier, and receipt into its [`FileRecord`](crate::model::FileRecord).

use std::collections::HashMap;

use aho_corasick::AhoCorasick;

use crate::fmt::thousands;
use crate::git::MAX_COMMITS;
use crate::model::{FileKind, GitSummary, ReceiptLine};
use crate::rules::{self, Rule};
use crate::scan::Scanned;

const DAY: i64 = 86_400;

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Strings whose presence in another file counts as a reference to `path`.
///
/// v1 is language-agnostic: the file name, plus common import spellings for code
/// (`dir/stem` for JS/TS/Go, `dir.stem` for Python, `mod stem` for Rust, ...).
fn reference_terms(path: &str, kind: FileKind) -> Vec<String> {
    let name = file_name(path);
    let mut terms = vec![name.to_string()];
    if !matches!(kind, FileKind::Code | FileKind::Test) {
        return terms;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    if stem.is_empty() {
        return terms;
    }
    terms.push(format!("./{stem}"));
    if let Some(parent) = path
        .rsplit_once('/')
        .and_then(|(dir, _)| dir.rsplit('/').next())
    {
        terms.push(format!("{parent}/{stem}"));
        terms.push(format!("{parent}.{stem}"));
    }
    match ext {
        "rs" => terms.push(format!("mod {stem}")),
        "py" | "pyi" => {
            terms.push(format!("import {stem}"));
            terms.push(format!("from .{stem}"));
            terms.push(format!("from {stem} import"));
        }
        _ => {}
    }
    terms
}

fn is_instruction_or_readme(path: &str, kind: FileKind) -> bool {
    kind == FileKind::AgentInstruction || file_name(path).to_ascii_lowercase().starts_with("readme")
}

struct References {
    referenced: Vec<bool>,
    /// First agent instruction file or README that references the file.
    by_instructions: Vec<Option<usize>>,
}

/// One pass over every kept file's contents with a multi-pattern automaton.
fn find_references(files: &[Scanned]) -> References {
    let mut patterns: Vec<String> = Vec::new();
    let mut owners: Vec<usize> = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if f.record.protected.is_some() {
            continue;
        }
        for term in reference_terms(&f.record.path, f.record.kind) {
            patterns.push(term);
            owners.push(i);
        }
    }

    let mut refs = References {
        referenced: vec![false; files.len()],
        by_instructions: vec![None; files.len()],
    };
    if patterns.is_empty() {
        return refs;
    }
    let ac = AhoCorasick::new(&patterns).expect("plain string patterns are valid");

    for (j, referrer) in files.iter().enumerate() {
        // Ignore files and Claude deny-rule settings only list paths to hide; a
        // file name in them is not a reference to that file.
        if rules::is_agent_exclusion_file(&referrer.record.path) {
            continue;
        }
        let Some(content) = &referrer.content else {
            continue;
        };
        let from_instructions =
            is_instruction_or_readme(&referrer.record.path, referrer.record.kind);
        for m in ac.find_overlapping_iter(content) {
            let i = owners[m.pattern().as_usize()];
            if i == j {
                continue;
            }
            refs.referenced[i] = true;
            if from_instructions && refs.by_instructions[i].is_none() {
                refs.by_instructions[i] = Some(j);
            }
        }
    }
    refs
}

/// For each file, the index of the first (by path) byte-identical file, if any.
fn find_duplicates(files: &[Scanned]) -> Vec<Option<usize>> {
    let mut first_seen: HashMap<(u64, u64), usize> = HashMap::new();
    let mut dup_of = vec![None; files.len()];
    for (i, f) in files.iter().enumerate() {
        let (Some(hash), None) = (f.hash, &f.record.protected) else {
            continue;
        };
        if f.record.tokens < rules::DUPLICATE_MIN_TOKENS {
            continue;
        }
        match first_seen.get(&(hash, f.record.bytes)) {
            Some(&original) => dup_of[i] = Some(original),
            None => {
                first_seen.insert((hash, f.record.bytes), i);
            }
        }
    }
    dup_of
}

fn days_ago(now: i64, t: i64) -> i64 {
    (now - t).max(0) / DAY
}

fn ago_text(days: i64) -> String {
    match days {
        0 => "today".to_string(),
        1 => "1 day ago".to_string(),
        d => format!("{d} days ago"),
    }
}

/// Score every file in place. `files` must be sorted by path (duplicates point at the
/// first copy in path order). `edges` marks files resolved by real import statements.
pub(crate) fn score(
    files: &mut [Scanned],
    git: Option<&GitSummary>,
    now: i64,
    edges: &crate::deps::ImportEdges,
    config: &crate::config::Config,
) {
    for f in files.iter_mut() {
        f.record.protected = rules::protection(&f.record.path, f.record.kind).map(str::to_string);
    }
    let refs = find_references(files);
    let dup_of = find_duplicates(files);
    let truncated = git.is_some_and(|g| g.history_truncated);

    let paths: Vec<String> = files.iter().map(|f| f.record.path.clone()).collect();
    for (i, f) in files.iter_mut().enumerate() {
        let rec = &mut f.record;
        if let Some(reason) = &rec.protected {
            rec.receipt = vec![ReceiptLine {
                rule: "veto".to_string(),
                points: 0,
                reason: format!("Protected: {reason}"),
            }];
            continue;
        }

        let name = file_name(&rec.path);
        let mut hits: Vec<(Rule, String)> = Vec::new();

        if !refs.referenced[i] && !edges.imported[i] {
            match rec.kind {
                FileKind::Docs => hits.push((
                    rules::ORPHAN_DOC,
                    format!("Unreferenced (no other file mentions {name})"),
                )),
                FileKind::Code if !rules::is_entrypoint(&rec.path) => hits.push((
                    rules::ORPHAN_CODE,
                    format!("Unreferenced (no imports or mentions of {name} found)"),
                )),
                _ => {}
            }
        }

        if let Some((rule, pattern)) = rules::naming(&rec.path, rec.kind) {
            hits.push((rule, format!("Matches noise naming pattern ({pattern})")));
        }
        if let Some(pattern) = config.noise_pattern(&rec.path) {
            hits.push((
                rules::NAME_CUSTOM,
                format!("Matches configured noise pattern ({pattern})"),
            ));
        }

        match &rec.git {
            Some(g) if !g.tracked => {
                let top_dir = rec.path.split_once('/').map(|(d, _)| d);
                match top_dir {
                    None => hits.push((
                        rules::UNTRACKED_ROOT,
                        "Untracked file in the repo root".into(),
                    )),
                    Some(d) if rules::DOC_DIRS.contains(&d) => {
                        hits.push((rules::UNTRACKED_ROOT, format!("Untracked file in {d}/")))
                    }
                    Some(_) => hits.push((rules::UNTRACKED, "Untracked file".into())),
                }
            }
            Some(g) => match (g.last_commit_time, g.commits_since) {
                (Some(t), Some(commits)) => {
                    let days = days_ago(now, t);
                    let stale = if days > rules::STALE_STRONG_DAYS
                        && commits >= rules::STALE_STRONG_COMMITS
                    {
                        Some(rules::STALE_STRONG)
                    } else if days > rules::STALE_DAYS && commits >= rules::STALE_COMMITS {
                        Some(rules::STALE)
                    } else {
                        None
                    };
                    if let Some(rule) = stale {
                        hits.push((
                            rule,
                            format!("Stale (untouched for {days} days / {commits} commits)"),
                        ));
                    }
                    if days < rules::RECENT_DAYS || commits < rules::RECENT_COMMITS {
                        let when = if commits < rules::RECENT_COMMITS {
                            format!("{commits} commits ago")
                        } else {
                            ago_text(days)
                        };
                        hits.push((
                            rules::RECENTLY_MODIFIED,
                            format!("Recently modified ({when})"),
                        ));
                    }
                }
                _ if truncated => hits.push((
                    rules::STALE_STRONG,
                    format!(
                        "Stale (not touched in the last {} commits)",
                        thousands(MAX_COMMITS as u64)
                    ),
                )),
                _ => {}
            },
            // Not a git repo: the filesystem time is the only recency signal.
            None => {
                if let Some(days) = rec.modified_time.map(|t| days_ago(now, t))
                    && days < rules::RECENT_DAYS
                {
                    hits.push((
                        rules::RECENTLY_MODIFIED,
                        format!("Recently modified ({})", ago_text(days)),
                    ));
                }
            }
        }

        let is_large_json =
            rec.kind == FileKind::Config && name.to_ascii_lowercase().ends_with(".json");
        if (rec.kind == FileKind::Data || is_large_json) && rec.tokens >= rules::BULK_MIN_TOKENS {
            hits.push((
                rules::BULK_DATA,
                format!("Large data file (~{} tokens)", thousands(rec.tokens)),
            ));
        }

        if let Some(original) = dup_of[i] {
            hits.push((
                rules::DUPLICATE,
                format!("Byte-identical copy of {}", paths[original]),
            ));
        }

        if let Some(j) = refs.by_instructions[i] {
            hits.push((
                rules::REFERENCED_BY_INSTRUCTIONS,
                format!("Referenced from {}", paths[j]),
            ));
        }

        // One hit per category: keep the strongest (largest absolute) rule in each.
        let mut best: Vec<(Rule, String)> = Vec::new();
        for (rule, reason) in hits {
            match best.iter_mut().find(|(r, _)| r.category == rule.category) {
                Some(slot) if rule.points.abs() > slot.0.points.abs() => *slot = (rule, reason),
                Some(_) => {}
                None => best.push((rule, reason)),
            }
        }
        best.sort_by_key(|(rule, _)| std::cmp::Reverse(rule.points));

        let total: i32 = best.iter().map(|(r, _)| r.points).sum();
        rec.score = total.clamp(0, 100) as u8;
        rec.tier = rules::tier(rec.score);
        rec.receipt = best
            .into_iter()
            .map(|(rule, reason)| ReceiptLine {
                rule: rule.id.to_string(),
                points: rule.points,
                reason,
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_terms_for_code_and_docs() {
        assert_eq!(reference_terms("docs/old.md", FileKind::Docs), ["old.md"]);
        assert_eq!(
            reference_terms("app/config.py", FileKind::Code),
            [
                "config.py",
                "./config",
                "app/config",
                "app.config",
                "import config",
                "from .config",
                "from config import"
            ]
        );
        assert_eq!(
            reference_terms("src/scan.rs", FileKind::Code),
            ["scan.rs", "./scan", "src/scan", "src.scan", "mod scan"]
        );
    }
}
