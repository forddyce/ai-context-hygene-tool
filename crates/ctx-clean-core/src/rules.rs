//! Rule table: every rule ID, weight, and threshold lives here so tuning is a one-file change.
//!
//! Design (see plan §4.1): the largest single weight is +40, so reaching the Safe tier (70)
//! always takes at least two independent signals. Only one rule per category counts.

use crate::model::{FileKind, Tier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Orphan,
    Naming,
    Untracked,
    Staleness,
    Bulk,
    Duplicate,
    Referenced,
    Recent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub id: &'static str,
    pub category: Category,
    pub points: i32,
}

const fn rule(id: &'static str, category: Category, points: i32) -> Rule {
    Rule {
        id,
        category,
        points,
    }
}

pub const ORPHAN_DOC: Rule = rule("noise.orphan.doc", Category::Orphan, 40);
pub const ORPHAN_CODE: Rule = rule("noise.orphan.code", Category::Orphan, 30);
pub const NAME_STRONG: Rule = rule("noise.name.strong", Category::Naming, 30);
pub const NAME_WEAK: Rule = rule("noise.name.weak", Category::Naming, 20);
pub const NAME_CUSTOM: Rule = rule("noise.name.custom", Category::Naming, 30);
pub const UNTRACKED_ROOT: Rule = rule("noise.git.untracked_root", Category::Untracked, 20);
pub const UNTRACKED: Rule = rule("noise.git.untracked", Category::Untracked, 10);
pub const STALE_STRONG: Rule = rule("noise.stale.strong", Category::Staleness, 30);
pub const STALE: Rule = rule("noise.stale", Category::Staleness, 20);
pub const BULK_DATA: Rule = rule("noise.bulk.data", Category::Bulk, 15);
pub const DUPLICATE: Rule = rule("noise.duplicate", Category::Duplicate, 30);
pub const REFERENCED_BY_INSTRUCTIONS: Rule = rule(
    "value.referenced_by_instructions",
    Category::Referenced,
    -30,
);
pub const RECENTLY_MODIFIED: Rule = rule("value.recently_modified", Category::Recent, -20);

/// All rules, for documentation and config validation.
pub const ALL_RULES: &[Rule] = &[
    ORPHAN_DOC,
    ORPHAN_CODE,
    NAME_STRONG,
    NAME_WEAK,
    NAME_CUSTOM,
    UNTRACKED_ROOT,
    UNTRACKED,
    STALE_STRONG,
    STALE,
    BULK_DATA,
    DUPLICATE,
    REFERENCED_BY_INSTRUCTIONS,
    RECENTLY_MODIFIED,
];

pub const SAFE_MIN_SCORE: u8 = 70;
pub const REVIEW_MIN_SCORE: u8 = 40;

pub const STALE_DAYS: i64 = 60;
pub const STALE_COMMITS: u32 = 20;
pub const STALE_STRONG_DAYS: i64 = 180;
pub const STALE_STRONG_COMMITS: u32 = 50;
pub const RECENT_DAYS: i64 = 14;
pub const RECENT_COMMITS: u32 = 10;
pub const BULK_MIN_TOKENS: u64 = 5_000;
/// Smaller identical files (empty `__init__.py`, shared tiny configs) are not worth flagging.
pub const DUPLICATE_MIN_TOKENS: u64 = 100;

// Context drift (advisory findings, no score).
pub const DRIFT_DEAD_PATH: &str = "drift.dead_path";
pub const DRIFT_DEAD_IMPORT: &str = "drift.dead_import";
pub const DRIFT_STALE_COMMAND: &str = "drift.stale_command";
pub const DRIFT_STALE_STACK: &str = "drift.stale_stack";
pub const DRIFT_DUPLICATE_INSTRUCTIONS: &str = "drift.duplicate_instructions";
pub const DRIFT_ALWAYS_LOADED_BUDGET: &str = "drift.always_loaded_budget";
/// Always-loaded instruction tokens above this are reported.
pub const ALWAYS_LOADED_BUDGET: u64 = 5_000;
/// Two instruction files sharing at least this many substantial lines are reported.
pub const DUPLICATE_INSTRUCTION_MIN_LINES: usize = 3;
/// Claude Code follows `@imports` up to this many hops.
pub const MAX_IMPORT_DEPTH: usize = 5;

/// Folders where an untracked file counts as "in the root or docs" (stronger signal).
pub const DOC_DIRS: &[&str] = &["docs", "doc", "notes"];

pub fn tier(score: u8) -> Tier {
    if score >= SAFE_MIN_SCORE {
        Tier::Safe
    } else if score >= REVIEW_MIN_SCORE {
        Tier::Review
    } else {
        Tier::Healthy
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dirs(path: &str) -> impl Iterator<Item = &str> {
    path.rsplit_once('/')
        .map(|(dir, _)| dir)
        .into_iter()
        .flat_map(|dir| dir.split('/'))
}

/// `(stem, extension)` of a lowercase file name; `"a.tar.gz"` -> `("a.tar", "gz")`.
fn split_name(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

const MANIFESTS: &[&str] = &[
    "package.json",
    "cargo.toml",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "go.mod",
    "gemfile",
    "composer.json",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "deno.json",
];

const TOOL_IGNORE_FILES: &[&str] = &[
    ".gitignore",
    ".gitattributes",
    ".dockerignore",
    ".cursorignore",
    ".cursorindexingignore",
    ".aiderignore",
    ".aiignore",
    ".geminiignore",
    ".codeiumignore",
];

const STANDARD_DOC_PREFIXES: &[&str] = &[
    "readme",
    "license",
    "licence",
    "copying",
    "notice",
    "changelog",
    "contributing",
    "security",
    "code_of_conduct",
];

const TOOL_CONFIG_DIRS: &[&str] = &[".github", ".claude", ".devin", ".cursor", ".windsurf"];

/// Files whose contents merely *list paths to exclude* (agent ignore files, Claude
/// deny-rule settings). A file name appearing there is not a use of the file, so
/// these are excluded from the reference search.
pub(crate) fn is_agent_exclusion_file(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    TOOL_IGNORE_FILES.contains(&name.as_str())
        || matches!(
            path,
            ".claude/settings.json" | ".claude/settings.local.json"
        )
}

/// Hard vetoes: files that are never flagged for cleanup. Returns the reason.
pub fn protection(path: &str, kind: FileKind) -> Option<&'static str> {
    let name = file_name(path).to_ascii_lowercase();
    let reason = match kind {
        FileKind::AgentInstruction => "agent instruction file",
        FileKind::Lockfile => "lockfile",
        // Shown in the token report, but managed by tooling rather than cleaned by hand.
        FileKind::Build => "build output/cache",
        _ if MANIFESTS.contains(&name.as_str()) || name.starts_with("requirements") => {
            "project manifest"
        }
        _ if name.starts_with(".env") => "environment/secrets file",
        _ if TOOL_IGNORE_FILES.contains(&name.as_str()) => "tool ignore file",
        _ if STANDARD_DOC_PREFIXES.iter().any(|p| name.starts_with(p)) => "standard project doc",
        _ if name == "dockerfile"
            || name.starts_with("docker-compose")
            || name.starts_with("compose.") =>
        {
            "infrastructure file"
        }
        _ if dirs(path).any(|d| d == "migrations") => "database migration",
        _ if dirs(path).any(|d| TOOL_CONFIG_DIRS.contains(&d)) => "agent/CI configuration",
        _ => return None,
    };
    Some(reason)
}

fn has_word_prefix(stem: &str, word: &str) -> bool {
    stem.strip_prefix(word).is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with(['_', '-', '.', ' '])
            || rest.starts_with(|c: char| c.is_ascii_digit())
    })
}

fn has_suffix_word(stem: &str, word: &str) -> bool {
    b"_-. ".iter().any(|sep| {
        stem.len() > word.len()
            && stem.ends_with(word)
            && stem.as_bytes()[stem.len() - word.len() - 1] == *sep
    })
}

/// `_v2`, `-v10`, ... anywhere in the stem.
fn has_version_suffix(stem: &str) -> bool {
    let b = stem.as_bytes();
    (1..b.len().saturating_sub(1)).any(|i| {
        (b[i - 1] == b'_' || b[i - 1] == b'-') && b[i] == b'v' && b[i + 1].is_ascii_digit()
    })
}

/// Agent scratch documents seen in real AI-built repos (plan, prompt, session notes, ...).
const AGENT_DOC_WORDS: &[&str] = &["plan", "notes", "session", "prompt", "handoff", "progress"];

/// Naming-pattern rule for a file, with the human-readable pattern that matched.
pub fn naming(path: &str, kind: FileKind) -> Option<(Rule, &'static str)> {
    let name = file_name(path).to_ascii_lowercase();
    let (stem, ext) = split_name(&name);

    let strong = [
        (has_suffix_word(stem, "old"), "*_old.*"),
        (
            has_suffix_word(stem, "backup") || has_suffix_word(stem, "bak"),
            "*_backup.*",
        ),
        (
            matches!(ext, "bak" | "orig" | "old"),
            "*.bak / *.orig / *.old",
        ),
        (has_suffix_word(stem, "copy"), "*_copy.*"),
        (has_suffix_word(stem, "deprecated"), "*_deprecated.*"),
        (stem.starts_with("scratch"), "scratch*"),
        (
            ["temp_", "tmp_", "temp-", "tmp-"]
                .iter()
                .any(|p| stem.starts_with(p)),
            "temp_* / tmp_*",
        ),
        (
            stem.starts_with("todo_old") || stem.starts_with("todo-old"),
            "TODO_OLD*",
        ),
    ];
    if let Some((_, pattern)) = strong.iter().find(|(hit, _)| *hit) {
        return Some((NAME_STRONG, pattern));
    }

    let is_doc = matches!(ext, "md" | "mdx" | "markdown" | "txt");
    let in_test_dir =
        dirs(path).any(|d| matches!(d, "tests" | "test" | "__tests__" | "spec" | "specs"));
    let is_code = matches!(kind, FileKind::Code | FileKind::Test);
    let weak = [
        (
            is_doc && AGENT_DOC_WORDS.iter().any(|w| has_word_prefix(stem, w)),
            "PLAN* / NOTES* / SESSION* / PROMPT* / HANDOFF* / PROGRESS* docs",
        ),
        (has_suffix_word(stem, "draft"), "*_draft.*"),
        (has_version_suffix(stem), "*_v[0-9]*"),
        (
            stem.starts_with("debug_") || stem.starts_with("debug-"),
            "debug_*",
        ),
        (
            is_code
                && !in_test_dir
                // Go and Rust keep `_test` files next to the code by convention.
                && !matches!(ext, "go" | "rs")
                && (stem.starts_with("test_") || stem.ends_with("_test")),
            "test_* outside test folders",
        ),
    ];
    weak.iter()
        .find(|(hit, _)| *hit)
        .map(|(_, pattern)| (NAME_WEAK, *pattern))
}

/// Code files that are run or loaded by convention rather than imported by name.
pub fn is_entrypoint(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    let (stem, _) = split_name(&name);
    const STEMS: &[&str] = &[
        "main",
        "index",
        "lib",
        "mod",
        "__init__",
        "__main__",
        "build",
        "setup",
        "conftest",
        "manage",
        "wsgi",
        "asgi",
        "app",
        "server",
        "cli",
        "page",
        "layout",
        "route",
        "loading",
        "error",
        "middleware",
        "not-found",
    ];
    const DIRS: &[&str] = &[
        "bin", "scripts", "script", "cmd", "examples", "example", "benches", "tools", "hooks",
    ];
    STEMS.contains(&stem)
        || stem.starts_with('+')
        || name.starts_with('.')
        || name.contains(".config.")
        || name.ends_with(".d.ts")
        || dirs(path).any(|d| DIRS.contains(&d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_tier_needs_two_signals() {
        let max = ALL_RULES.iter().map(|r| r.points).max().unwrap();
        assert!(max < SAFE_MIN_SCORE as i32);
    }

    #[test]
    fn protects_vetoed_files() {
        let cases = [
            ("CLAUDE.md", FileKind::AgentInstruction, true),
            ("pkg/README.md", FileKind::Docs, true),
            ("LICENSE-MIT", FileKind::Docs, true),
            ("web/package.json", FileKind::Config, true),
            ("requirements.txt", FileKind::Config, true),
            (".env.local", FileKind::Config, true),
            (".github/workflows/ci.yml", FileKind::Config, true),
            ("db/migrations/001.sql", FileKind::Data, true),
            ("Dockerfile", FileKind::Config, true),
            ("Cargo.lock", FileKind::Lockfile, true),
            ("node_modules/a/index.d.ts", FileKind::Build, true),
            ("docs/old.md", FileKind::Docs, false),
            ("src/main.rs", FileKind::Code, false),
        ];
        for (path, kind, protected) in cases {
            assert_eq!(protection(path, kind).is_some(), protected, "{path}");
        }
    }

    #[test]
    fn matches_naming_patterns() {
        let strong = [
            "docs/architecture_v1_old.md",
            "api-backup.ts",
            "config.bak",
            "utils copy.py",
            "scratch.py",
            "tmp_test.js",
            "TODO_OLD.md",
        ];
        for path in strong {
            assert_eq!(
                naming(path, FileKind::Code).map(|n| n.0),
                Some(NAME_STRONG),
                "{path}"
            );
        }
        let weak = [
            ("PLAN.md", FileKind::Docs),
            ("plan.md", FileKind::Docs),
            ("SESSION_RESUME.md", FileKind::Docs),
            ("notes-2024.md", FileKind::Docs),
            ("spec_draft.md", FileKind::Docs),
            ("api_v2.py", FileKind::Code),
            ("debug_parser.py", FileKind::Code),
            ("test_recommendations.py", FileKind::Test),
        ];
        for (path, kind) in weak {
            assert_eq!(naming(path, kind).map(|n| n.0), Some(NAME_WEAK), "{path}");
        }
        let none = [
            ("planets.md", FileKind::Docs),
            ("folder.rs", FileKind::Code),
            ("bold.css", FileKind::Code),
            ("tests/test_api.py", FileKind::Test),
            ("parser_test.go", FileKind::Test),
            ("src/plan.rs", FileKind::Code),
            ("provider.ts", FileKind::Code),
        ];
        for (path, kind) in none {
            assert_eq!(naming(path, kind), None, "{path}");
        }
    }

    #[test]
    fn detects_entrypoints() {
        for path in [
            "src/main.rs",
            "src/index.ts",
            "app/__init__.py",
            "vite.config.ts",
            "scripts/release.sh",
            "src/routes/+page.svelte",
            "types/global.d.ts",
        ] {
            assert!(is_entrypoint(path), "{path}");
        }
        assert!(!is_entrypoint("src/utils/format.ts"));
    }
}
