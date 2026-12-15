//! Repository walking, binary detection, and token estimation.

use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ignore::{WalkBuilder, WalkState};

use crate::classify::{classify, is_always_loaded};
use crate::git::GitInfo;
use crate::model::{FileKind, FileRecord, KindSummary, Report, Tier, TierSummary, Totals};
use crate::{deps, drift, noise};

/// Bytes inspected for a NUL byte to decide whether a file is binary.
const BINARY_SNIFF_BYTES: usize = 8 * 1024;
/// Files larger than this are not decoded; tokens are estimated from the byte size.
const MAX_DECODE_BYTES: u64 = 10 * 1024 * 1024;
/// Rough average characters per token for modern BPE tokenizers.
const CHARS_PER_TOKEN: u64 = 4;

#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// Also scan files excluded by `.gitignore`/`.ignore` (build output, caches, ...).
    pub include_ignored: bool,
}

/// Estimated token count for a piece of text (`chars / 4`, rounded up).
pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(CHARS_PER_TOKEN)
}

/// A scanned text file plus the data the noise checks need but the report doesn't keep.
pub(crate) struct Scanned {
    pub record: FileRecord,
    /// Full text, kept only for files that may reference others (not data/build/lockfiles).
    pub content: Option<String>,
    /// Hash of the full contents (absent for files too large to read fully).
    pub hash: Option<u64>,
}

fn count_tokens(text: &str, tokenizer: Option<&tiktoken_rs::CoreBPE>) -> u64 {
    tokenizer.map_or_else(
        || estimate_tokens(text),
        |bpe| bpe.count_ordinary(text) as u64,
    )
}

enum Entry {
    File(Box<Scanned>),
    Binary,
    Unreadable,
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Scan `root`, score every file for noise, and build a [`Report`].
pub fn scan(root: &Path, opts: &ScanOptions) -> Result<Report> {
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot access {}", root.display()))?;
    if !root.is_dir() {
        bail!("{} is not a directory", root.display());
    }

    let config = crate::config::Config::load(&root)?;
    let tokenizer = match config.tokenizer {
        crate::config::Tokenizer::Chars => None,
        crate::config::Tokenizer::Cl100kBase => Some(
            tiktoken_rs::cl100k_base()
                .context("cannot initialize bundled cl100k_base tokenizer")?,
        ),
    };
    let now = unix_now();
    let git = GitInfo::collect(&root);
    let entries = walk(&root, opts, tokenizer.as_ref());

    let mut totals = Totals::default();
    let mut scanned = Vec::new();
    for entry in entries {
        match entry {
            Entry::Binary => totals.skipped_binary += 1,
            Entry::Unreadable => totals.skipped_unreadable += 1,
            Entry::File(mut s) => {
                s.record.git = git.as_ref().map(|g| g.file(&s.record.path));
                scanned.push(*s);
            }
        }
    }
    scanned.sort_by(|a, b| a.record.path.cmp(&b.record.path));

    // Files pulled in via CLAUDE.md `@imports` are always-loaded too, so resolve them
    // before computing totals.
    drift::resolve_claude_imports(&mut scanned);
    for s in &scanned {
        let rec = &s.record;
        totals.files += 1;
        totals.bytes += rec.bytes;
        totals.tokens += rec.tokens;
        if rec.always_loaded {
            totals.always_loaded_tokens += rec.tokens;
        }
    }

    let git_summary = git.and_then(|g| g.summary);
    let (mut dep_findings, import_edges) = deps::analyze(&scanned);
    noise::score(
        &mut scanned,
        git_summary.as_ref(),
        now,
        &import_edges,
        &config,
    );
    for file in &mut scanned {
        let rec = &mut file.record;
        if rec.protected.is_none() && config.protects(&rec.path) {
            rec.protected = Some("Protected by repository configuration".into());
            rec.score = 0;
            rec.receipt = vec![crate::model::ReceiptLine {
                rule: "veto".into(),
                points: 0,
                reason: "Protected by repository configuration".into(),
            }];
        }
        rec.tier = config.tier(rec.score);
    }
    dep_findings.retain(|d| !config.dependency_allowlist.contains(&d.package));
    let mut drift = drift::check(&scanned, &root, totals.always_loaded_tokens, &|text| {
        count_tokens(text, tokenizer.as_ref())
    });
    drift.retain(|d| !config.drift_allowlist.contains(&d.rule));
    let files: Vec<FileRecord> = scanned.into_iter().map(|s| s.record).collect();
    let mut token_estimator = if tokenizer.is_some() {
        "cl100k_base".to_string()
    } else {
        format!("chars/{CHARS_PER_TOKEN}")
    };
    if files.iter().any(|f| f.bytes > MAX_DECODE_BYTES) {
        token_estimator.push_str(" (files > 10 MiB: bytes/4)");
    }

    Ok(Report {
        schema_version: crate::SCHEMA_VERSION,
        tool_version: crate::VERSION.to_string(),
        root: root.display().to_string(),
        generated_at: now,
        token_estimator,
        git: git_summary,
        totals,
        tiers: summarize_tiers(&files),
        by_kind: summarize_kinds(&files),
        files,
        drift,
        deps: dep_findings,
    })
}

fn summarize_tiers(files: &[FileRecord]) -> TierSummary {
    let mut t = TierSummary::default();
    for f in files {
        match f.tier {
            Tier::Safe => {
                t.safe_files += 1;
                t.safe_tokens += f.tokens;
            }
            Tier::Review => {
                t.review_files += 1;
                t.review_tokens += f.tokens;
            }
            Tier::Healthy => {}
        }
    }
    t
}

fn walk(root: &Path, opts: &ScanOptions, tokenizer: Option<&tiktoken_rs::CoreBPE>) -> Vec<Entry> {
    let mut builder = WalkBuilder::new(root);
    builder.hidden(false).require_git(false).filter_entry(|e| {
        !matches!(
            e.file_name().to_str(),
            Some(".git" | ".ctx-archive" | ".ctx-clean")
        )
    });
    if opts.include_ignored {
        builder
            .git_ignore(false)
            .git_global(false)
            .git_exclude(false)
            .ignore(false)
            .parents(false);
    }

    let (tx, rx) = mpsc::channel();
    builder.build_parallel().run(|| {
        let tx = tx.clone();
        let root: PathBuf = root.to_path_buf();
        Box::new(move |result| {
            if let Ok(dent) = result
                && dent.file_type().is_some_and(|t| t.is_file())
            {
                let _ = tx.send(read_entry(&root, dent.path(), tokenizer));
            }
            WalkState::Continue
        })
    });
    drop(tx);
    rx.into_iter().collect()
}

fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<_> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    Some(parts.join("/"))
}

fn read_entry(root: &Path, path: &Path, tokenizer: Option<&tiktoken_rs::CoreBPE>) -> Entry {
    let Some(rel) = relative_path(root, path) else {
        return Entry::Unreadable;
    };
    let Ok(mut file) = File::open(path) else {
        return Entry::Unreadable;
    };
    let Ok(meta) = file.metadata() else {
        return Entry::Unreadable;
    };
    let bytes = meta.len();
    let modified_time = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);

    let mut head = vec![0; BINARY_SNIFF_BYTES.min(bytes as usize)];
    if file.read_exact(&mut head).is_err() {
        return Entry::Unreadable;
    }
    if head.contains(&0) {
        return Entry::Binary;
    }

    let (tokens, text, hash) = if bytes > MAX_DECODE_BYTES {
        (
            bytes.div_ceil(CHARS_PER_TOKEN),
            String::from_utf8_lossy(&head).into_owned(),
            None,
        )
    } else {
        let mut buf = head;
        if file.read_to_end(&mut buf).is_err() {
            return Entry::Unreadable;
        }
        let mut hasher = DefaultHasher::new();
        buf.hash(&mut hasher);
        let text = String::from_utf8_lossy(&buf).into_owned();
        let tokens = count_tokens(&text, tokenizer);
        (tokens, text, Some(hasher.finish()))
    };

    let kind = classify(&rel);
    let always_loaded = is_always_loaded(&rel, &text);
    let keep_content =
        hash.is_some() && !matches!(kind, FileKind::Data | FileKind::Build | FileKind::Lockfile);

    Entry::File(Box::new(Scanned {
        record: FileRecord {
            path: rel,
            kind,
            bytes,
            tokens,
            always_loaded,
            modified_time,
            git: None,
            score: 0,
            tier: Tier::Healthy,
            receipt: Vec::new(),
            protected: None,
        },
        content: keep_content.then_some(text),
        hash,
    }))
}

fn summarize_kinds(files: &[FileRecord]) -> Vec<KindSummary> {
    let mut by_kind: Vec<KindSummary> = FileKind::ALL
        .iter()
        .map(|&kind| KindSummary {
            kind,
            files: 0,
            tokens: 0,
        })
        .collect();
    for f in files {
        let k = by_kind
            .iter_mut()
            .find(|k| k.kind == f.kind)
            .expect("all kinds listed");
        k.files += 1;
        k.tokens += f.tokens;
    }
    by_kind.retain(|k| k.files > 0);
    by_kind.sort_by_key(|k| std::cmp::Reverse(k.tokens));
    by_kind
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_tokens() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        // Counts characters, not bytes.
        assert_eq!(estimate_tokens("ééééé"), 2);
    }
}
