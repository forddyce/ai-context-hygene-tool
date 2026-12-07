//! File kind classification and "always-loaded" detection.

use crate::model::FileKind;

/// Instruction files that agents load at session start when they sit at the scan root.
const ROOT_INSTRUCTION_FILES: &[&str] = &[
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    "GEMINI.md",
    ".cursorrules",
    ".windsurfrules",
    ".clinerules",
    ".github/copilot-instructions.md",
];

/// Instruction file names that also count when nested (loaded on demand for that subtree).
const NESTED_INSTRUCTION_NAMES: &[&str] =
    &["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md", "GEMINI.md"];

/// Directories whose text files are agent instructions, rules, skills, or commands.
const INSTRUCTION_DIRS: &[&str] = &[
    ".cursor/rules/",
    ".windsurf/rules/",
    ".clinerules/",
    ".github/instructions/",
    ".claude/",
    ".devin/",
];

const BUILD_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".cache",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".venv",
    "venv",
    "coverage",
    "vendor",
];

const TEST_DIRS: &[&str] = &["tests", "test", "__tests__", "spec", "specs"];

const LOCKFILES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "Cargo.lock",
    "poetry.lock",
    "uv.lock",
    "Pipfile.lock",
    "Gemfile.lock",
    "composer.lock",
    "go.sum",
    "flake.lock",
];

const CODE_EXTS: &[&str] = &[
    "rs", "py", "pyi", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "java", "kt",
    "kts", "swift", "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "cs", "fs", "rb", "php", "scala",
    "sh", "bash", "zsh", "fish", "ps1", "lua", "dart", "ex", "exs", "erl", "hs", "ml", "clj",
    "vue", "svelte", "astro", "html", "htm", "css", "scss", "sass", "less", "zig", "nim", "r",
    "jl", "pl", "m", "mm",
];

const DOC_EXTS: &[&str] = &["md", "mdx", "markdown", "txt", "rst", "adoc", "org"];

/// Extension-less doc files such as `LICENSE-MIT` or `COPYING`.
const DOC_NAME_PREFIXES: &[&str] = &["LICENSE", "LICENCE", "COPYING", "NOTICE", "AUTHORS"];

const CONFIG_EXTS: &[&str] = &[
    "json",
    "jsonc",
    "json5",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "xml",
    "properties",
    "env",
    "editorconfig",
    "gitignore",
    "gitattributes",
    "npmrc",
    "nvmrc",
];

const CONFIG_NAMES: &[&str] = &[
    "Dockerfile",
    "Makefile",
    "justfile",
    "Justfile",
    "Procfile",
    "CMakeLists.txt",
];

const DATA_EXTS: &[&str] = &["csv", "tsv", "log", "sql", "ndjson", "jsonl"];

/// Whether `ext` (lowercase, without the dot) is a file extension this tool recognizes.
pub fn is_known_extension(ext: &str) -> bool {
    CODE_EXTS.contains(&ext)
        || DOC_EXTS.contains(&ext)
        || CONFIG_EXTS.contains(&ext)
        || DATA_EXTS.contains(&ext)
        || matches!(
            ext,
            "lock" | "mdc" | "ipynb" | "proto" | "graphql" | "prisma" | "tf"
        )
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `.gitignore` -> `gitignore`; `Makefile` -> `None`.
fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, ext)| ext)
}

fn dir_components(path: &str) -> impl Iterator<Item = &str> {
    path.rsplit_once('/')
        .map(|(dir, _)| dir)
        .into_iter()
        .flat_map(|dir| dir.split('/'))
}

fn is_instruction(path: &str) -> bool {
    let name = file_name(path);
    ROOT_INSTRUCTION_FILES.contains(&path)
        || NESTED_INSTRUCTION_NAMES.contains(&name)
        || INSTRUCTION_DIRS.iter().any(|d| {
            path.starts_with(d) && {
                let ext = extension(name).unwrap_or("");
                matches!(ext, "md" | "mdc" | "txt") || d.starts_with(".clinerules")
            }
        })
}

fn is_test(path: &str, name: &str) -> bool {
    dir_components(path).any(|c| TEST_DIRS.contains(&c))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.starts_with("test_")
}

/// Classify a file by its path relative to the scan root (`/` separators).
pub fn classify(path: &str) -> FileKind {
    let name = file_name(path);
    let ext = extension(name).map(str::to_ascii_lowercase);
    let ext = ext.as_deref().unwrap_or("");

    if is_instruction(path) {
        return FileKind::AgentInstruction;
    }
    if dir_components(path).any(|c| BUILD_DIRS.contains(&c))
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || ext == "map"
    {
        return FileKind::Build;
    }
    if LOCKFILES.contains(&name) || ext == "lock" {
        return FileKind::Lockfile;
    }
    if CODE_EXTS.contains(&ext) {
        return if is_test(path, name) {
            FileKind::Test
        } else {
            FileKind::Code
        };
    }
    if CONFIG_NAMES.contains(&name) || (name.starts_with("requirements") && ext == "txt") {
        return FileKind::Config;
    }
    if DOC_EXTS.contains(&ext) || DOC_NAME_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return FileKind::Docs;
    }
    if CONFIG_EXTS.contains(&ext) || name.starts_with(".env") {
        return FileKind::Config;
    }
    if DATA_EXTS.contains(&ext) {
        return FileKind::Data;
    }
    FileKind::Other
}

/// Whether agents load this file automatically on every session.
///
/// `content` is used to detect always-apply rule files (Cursor `alwaysApply: true`,
/// Windsurf `trigger: always_on`). Nested `CLAUDE.md`/`AGENTS.md` files are loaded on
/// demand for their subtree, so they are not counted as always-loaded.
pub fn is_always_loaded(path: &str, content: &str) -> bool {
    if ROOT_INSTRUCTION_FILES.contains(&path) || path.starts_with(".clinerules/") {
        return true;
    }
    let front_matter = || {
        content
            .strip_prefix("---")
            .and_then(|rest| rest.split_once("\n---"))
            .map(|(fm, _)| fm)
            .unwrap_or("")
    };
    if path.starts_with(".cursor/rules/") {
        return front_matter()
            .lines()
            .any(|l| l.replace(' ', "") == "alwaysApply:true");
    }
    if path.starts_with(".windsurf/rules/") {
        return front_matter()
            .lines()
            .any(|l| l.replace(' ', "") == "trigger:always_on");
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_kinds() {
        let cases = [
            ("CLAUDE.md", FileKind::AgentInstruction),
            ("packages/api/AGENTS.md", FileKind::AgentInstruction),
            (".cursor/rules/style.mdc", FileKind::AgentInstruction),
            (".claude/commands/review.md", FileKind::AgentInstruction),
            (".claude/settings.json", FileKind::Config),
            ("src/main.rs", FileKind::Code),
            ("src/app.test.ts", FileKind::Test),
            ("tests/cli.rs", FileKind::Test),
            ("README.md", FileKind::Docs),
            ("docs/notes.txt", FileKind::Docs),
            ("requirements-dev.txt", FileKind::Config),
            ("CMakeLists.txt", FileKind::Config),
            ("Cargo.toml", FileKind::Config),
            (".env.local", FileKind::Config),
            ("Dockerfile", FileKind::Config),
            ("Cargo.lock", FileKind::Lockfile),
            ("web/package-lock.json", FileKind::Lockfile),
            ("data/dump.csv", FileKind::Data),
            ("node_modules/x/index.js", FileKind::Build),
            ("public/app.min.js", FileKind::Build),
            ("LICENSE-APACHE", FileKind::Docs),
            ("assets/logo.svg", FileKind::Other),
        ];
        for (path, kind) in cases {
            assert_eq!(classify(path), kind, "{path}");
        }
    }

    #[test]
    fn detects_always_loaded() {
        assert!(is_always_loaded("CLAUDE.md", ""));
        assert!(is_always_loaded(".github/copilot-instructions.md", ""));
        assert!(!is_always_loaded("sub/CLAUDE.md", ""));
        assert!(is_always_loaded(
            ".cursor/rules/a.mdc",
            "---\ndescription: x\nalwaysApply: true\n---\nbody"
        ));
        assert!(!is_always_loaded(
            ".cursor/rules/b.mdc",
            "---\nalwaysApply: false\n---\nbody"
        ));
        assert!(is_always_loaded(
            ".windsurf/rules/c.md",
            "---\ntrigger: always_on\n---\n"
        ));
        assert!(!is_always_loaded("README.md", ""));
    }
}
