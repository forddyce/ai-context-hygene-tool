//! Plain-text rendering of reports for the terminal.

use std::io::{self, Write};

use ctx_clean_core::fmt::thousands;
use ctx_clean_core::{FileRecord, Report, Tier};

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn ago(now: i64, then: i64) -> String {
    let days = (now - then).max(0) / 86_400;
    match days {
        0 => "today".to_string(),
        1 => "1 day ago".to_string(),
        d => format!("{d} days ago"),
    }
}

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

fn plural(n: u64, word: &str) -> String {
    format!("{} {word}{}", thousands(n), if n == 1 { "" } else { "s" })
}

fn approx(n: u64) -> String {
    format!("~{}", thousands(n))
}

pub fn scan_summary(out: &mut impl Write, r: &Report, top: usize) -> io::Result<()> {
    let t = &r.totals;
    writeln!(out, "ctx-clean scan · {}", r.root)?;
    writeln!(out, "Token estimator: {}", r.token_estimator)?;
    writeln!(out)?;
    writeln!(
        out,
        "  {:<15}{:<14}{} tokens  ({})",
        "Total",
        plural(t.files, "file"),
        approx(t.tokens),
        human_bytes(t.bytes)
    )?;

    let always: Vec<_> = r.files.iter().filter(|f| f.always_loaded).collect();
    writeln!(
        out,
        "  {:<15}{:<14}{} tokens  (paid on every agent session)",
        "Always-loaded",
        plural(always.len() as u64, "file"),
        approx(t.always_loaded_tokens)
    )?;

    match &r.git {
        Some(g) => {
            let untracked = r
                .files
                .iter()
                .filter(|f| f.git.as_ref().is_some_and(|g| !g.tracked))
                .count() as u64;
            let last = g
                .head_commit_time
                .map(|h| format!(", last {}", ago(r.generated_at, h)))
                .unwrap_or_default();
            let truncated = if g.history_truncated {
                " (history truncated)"
            } else {
                ""
            };
            writeln!(
                out,
                "  {:<15}{}{last}{truncated} · {} untracked",
                "Git",
                plural(g.total_commits as u64, "commit"),
                plural(untracked, "file"),
            )?;
        }
        None => writeln!(out, "  {:<15}not a git repository", "Git")?,
    }
    if t.skipped_binary + t.skipped_unreadable > 0 {
        writeln!(
            out,
            "  {:<15}{} binary, {} unreadable",
            "Skipped",
            thousands(t.skipped_binary),
            thousands(t.skipped_unreadable)
        )?;
    }

    if r.files.is_empty() {
        return Ok(());
    }

    writeln!(out)?;
    writeln!(out, "By kind")?;
    for k in &r.by_kind {
        writeln!(
            out,
            "  {:<20}{:>12}  {:>12} tokens  {:>5.1}%",
            k.kind.label(),
            plural(k.files, "file"),
            approx(k.tokens),
            percent(k.tokens, t.tokens)
        )?;
    }

    writeln!(out)?;
    writeln!(out, "Top directories")?;
    for d in r.top_level_dirs().iter().take(top) {
        writeln!(
            out,
            "  {:<20}{:>12}  {:>12} tokens  {:>5.1}%",
            d.path,
            plural(d.files, "file"),
            approx(d.tokens),
            percent(d.tokens, t.tokens)
        )?;
    }

    writeln!(out)?;
    writeln!(out, "Top {top} files by tokens")?;
    for f in r.top_files(top) {
        writeln!(
            out,
            "  {:>12}  {:<20}{}",
            approx(f.tokens),
            f.kind.label(),
            f.path
        )?;
    }

    if !always.is_empty() {
        writeln!(out)?;
        writeln!(out, "Always-loaded files")?;
        for f in always {
            writeln!(out, "  {:>12}  {}", approx(f.tokens), f.path)?;
        }
    }
    Ok(())
}

/// One flagged file with its full scoring receipt.
pub fn receipt(out: &mut impl Write, f: &FileRecord) -> io::Result<()> {
    writeln!(
        out,
        "{}  |  {} tokens  |  Score: {} [{}]",
        f.path,
        approx(f.tokens),
        f.score,
        f.tier.label()
    )?;
    let last = f.receipt.len().saturating_sub(1);
    for (i, line) in f.receipt.iter().enumerate() {
        let branch = if i == last { "└─" } else { "├─" };
        writeln!(
            out,
            "  {branch} {:<4} {:<64} {}",
            format!("{:+}", line.points),
            line.reason,
            line.rule
        )?;
    }
    Ok(())
}

pub fn check_summary(out: &mut impl Write, r: &Report) -> io::Result<()> {
    let t = &r.tiers;
    writeln!(out, "ctx-clean check · {}", r.root)?;
    writeln!(out, "Token estimator: {}", r.token_estimator)?;
    writeln!(out)?;
    writeln!(
        out,
        "  {:<15}{:<14}{} tokens",
        "Safe to clean",
        plural(t.safe_files, "file"),
        approx(t.safe_tokens)
    )?;
    writeln!(
        out,
        "  {:<15}{:<14}{} tokens",
        "Review first",
        plural(t.review_files, "file"),
        approx(t.review_tokens)
    )?;
    writeln!(
        out,
        "  {:<15}{}",
        "Context drift",
        plural(r.drift.len() as u64, "finding")
    )?;
    writeln!(
        out,
        "  {:<15}{}",
        "Dependencies",
        plural(r.deps.len() as u64, "finding")
    )?;
    if r.git.is_none() {
        writeln!(
            out,
            "  (not a git repository: staleness and untracked checks were skipped)"
        )?;
    }

    for tier in [Tier::Safe, Tier::Review] {
        let files: Vec<_> = r
            .findings(tier)
            .into_iter()
            .filter(|f| f.tier == tier)
            .collect();
        if files.is_empty() {
            continue;
        }
        writeln!(out)?;
        writeln!(out, "{}", tier.label())?;
        for f in files {
            writeln!(out)?;
            receipt(out, f)?;
        }
    }
    if !r.drift.is_empty() {
        writeln!(out)?;
        writeln!(out, "CONTEXT DRIFT")?;
        writeln!(out)?;
        for d in &r.drift {
            let location = match d.line {
                Some(line) => format!("{}:{line}", d.path),
                None => d.path.clone(),
            };
            writeln!(out, "{location}  {}", d.message)?;
            writeln!(out, "  └─ {}", d.rule)?;
        }
    }
    if !r.deps.is_empty() {
        writeln!(out)?;
        writeln!(out, "DEPENDENCY HYGIENE")?;
        writeln!(out)?;
        for d in &r.deps {
            writeln!(out, "{d_name}  {}", d.message, d_name = d.package)?;
            writeln!(out, "  └─ {}", d.rule)?;
            for f in &d.imported_by {
                writeln!(out, "    imported by {f}")?;
            }
        }
    }
    if t.safe_files + t.review_files == 0 && r.drift.is_empty() && r.deps.is_empty() {
        writeln!(out)?;
        writeln!(out, "No files flagged.")?;
    }
    Ok(())
}

/// Print the change list of a planned action (used for both dry-run and confirmation).
pub fn action_plan(
    out: &mut impl Write,
    plan: &ctx_clean_core::ActionOutcome,
    dry_run: bool,
) -> io::Result<()> {
    if dry_run {
        writeln!(out, "Dry run — no files will be changed.")?;
    } else {
        writeln!(out, "Planned changes:")?;
    }
    for c in &plan.changes {
        writeln!(out, "  {} — {}", c.file, c.detail)?;
    }
    for w in &plan.warnings {
        writeln!(out, "  warning: {w}")?;
    }
    Ok(())
}

pub fn action_outcome(out: &mut impl Write, o: &ctx_clean_core::ActionOutcome) -> io::Result<()> {
    writeln!(out, "Done.")?;
    for w in &o.warnings {
        writeln!(out, "  warning: {w}")?;
    }
    if let Some(id) = &o.entry_id {
        writeln!(
            out,
            "Recorded as {id} — undo with `ctx-clean restore {id}`."
        )?;
    }
    Ok(())
}

pub fn manifest_list(out: &mut impl Write, m: &ctx_clean_core::Manifest) -> io::Result<()> {
    if m.entries.is_empty() {
        writeln!(out, "No actions recorded yet.")?;
        return Ok(());
    }
    writeln!(out, "Action history:")?;
    for e in &m.entries {
        let state = if e.undone { " (undone)" } else { "" };
        writeln!(
            out,
            "  {}  {}  {}{}",
            e.id,
            e.action.label(),
            plural(e.items.len() as u64, "path"),
            state
        )?;
        for item in &e.items {
            writeln!(out, "    {}", item.path)?;
        }
    }
    Ok(())
}

pub fn restore_outcome(out: &mut impl Write, o: &ctx_clean_core::RestoreOutcome) -> io::Result<()> {
    for r in &o.restored {
        writeln!(out, "  {r}")?;
    }
    for w in &o.warnings {
        writeln!(out, "  warning: {w}")?;
    }
    if o.restored.is_empty() && o.warnings.is_empty() {
        writeln!(out, "Nothing to restore.")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(ago(10 * 86_400, 0), "10 days ago");
    }
}
