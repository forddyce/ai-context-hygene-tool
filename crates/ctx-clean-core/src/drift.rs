//! Context drift: agent instruction files (and READMEs) that describe a repo that no
//! longer exists. All checks are deterministic and advisory; findings point at a line.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::classify::is_known_extension;
use crate::fmt::thousands;
use crate::model::{DriftFinding, FileKind};
use crate::rules;
use crate::scan::Scanned;

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

fn is_claude_memory(path: &str) -> bool {
    matches!(file_name(path), "CLAUDE.md" | "CLAUDE.local.md")
}

fn is_readme(path: &str) -> bool {
    file_name(path).to_ascii_lowercase().starts_with("readme")
}

/// A line of a markdown file, with whether it sits inside a fenced code block.
struct MdLine<'a> {
    no: usize,
    text: &'a str,
    fenced: bool,
    /// Inside a fence whose language is a shell (or unspecified): commands live here,
    /// unlike ```text / ```json blocks that usually hold example output.
    shell: bool,
}

fn md_lines(content: &str) -> Vec<MdLine<'_>> {
    let mut fence: Option<bool> = None;
    let mut out = Vec::new();
    for (i, text) in content.lines().enumerate() {
        let t = text.trim_start();
        if let Some(info) = t.strip_prefix("```").or_else(|| t.strip_prefix("~~~")) {
            fence = match fence {
                Some(_) => None,
                None => {
                    let lang = info.split_whitespace().next().unwrap_or("");
                    Some(matches!(
                        lang,
                        "" | "sh"
                            | "bash"
                            | "zsh"
                            | "fish"
                            | "shell"
                            | "console"
                            | "ps1"
                            | "powershell"
                            | "pwsh"
                    ))
                }
            };
            continue;
        }
        out.push(MdLine {
            no: i + 1,
            text,
            fenced: fence.is_some(),
            shell: fence.unwrap_or(false),
        });
    }
    out
}

/// Split a non-fenced line into inline code spans and prose segments.
fn split_inline(line: &str) -> (Vec<&str>, Vec<&str>) {
    let mut code = Vec::new();
    let mut prose = Vec::new();
    for (i, part) in line.split('`').enumerate() {
        if i % 2 == 1 { &mut code } else { &mut prose }.push(part);
    }
    (code, prose)
}

/// Normalize `p` relative to `base` (both `/`-separated, root-relative). `None` if it
/// escapes the root.
fn normalize(base: &str, p: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            c => parts.push(c),
        }
    }
    Some(parts.join("/"))
}

/// Strip quotes, trailing punctuation, and a `:line[:col]` suffix from a token.
fn clean_token(tok: &str) -> &str {
    let mut t = tok
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ','))
        .trim_end_matches(['.', ':', ',', ';', '!', '?']);
    while let Some((head, tail)) = t.rsplit_once(':') {
        if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
            t = head;
        } else {
            break;
        }
    }
    t
}

/// Well-known technology names that look like file names.
const TECH_NAMES: &[&str] = &[
    "node.js",
    "next.js",
    "nuxt.js",
    "vue.js",
    "express.js",
    "three.js",
    "d3.js",
    "chart.js",
    "socket.io",
    "nest.js",
    "react.js",
    "deno.js",
    "bun.js",
    "solid.js",
    "alpine.js",
];

/// A token from inline code that looks like a repo path.
struct PathRef {
    path: String,
    dir_hint: bool,
    /// No extension and no trailing slash: only trust it if its first component exists.
    ambiguous: bool,
}

fn path_candidate(tok: &str) -> Option<PathRef> {
    let tok = clean_token(tok);
    let bad_start = tok.starts_with(['/', '~', '$', '-', '@', '#'])
        || (tok.starts_with('.')
            && !tok.starts_with("./")
            && !tok.starts_with("../")
            && !is_dotfile_path(tok));
    if tok.len() < 3
        || bad_start
        || tok.contains("://")
        || tok.starts_with("www.")
        || tok.contains(|c: char| "*?<>{}[]=$|()`'\"\\,!#%^&+;".contains(c) || c.is_whitespace())
        || tok.contains("path/to")
        || tok.contains("...")
    {
        return None;
    }
    let dir_hint = tok.ends_with('/');
    let trimmed = tok.trim_end_matches('/');
    let last = file_name(trimmed);
    let has_ext = last.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && stem.chars().any(|c| c.is_ascii_alphabetic())
            && is_known_extension(&ext.to_ascii_lowercase())
    });
    let dotfile = last.starts_with('.')
        && last.len() >= 3
        && last[1..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');

    if !trimmed.contains('/') {
        if TECH_NAMES.contains(&trimmed.to_ascii_lowercase().as_str())
            || !(has_ext || dotfile || dir_hint)
        {
            return None;
        }
    } else {
        let first = trimmed.split('/').find(|c| *c != "." && *c != "..")?;
        // `example.com/foo`
        if first.contains('.') && !first.starts_with('.') {
            return None;
        }
    }
    Some(PathRef {
        path: trimmed.to_string(),
        dir_hint,
        ambiguous: trimmed.contains('/') && !has_ext && !dotfile && !dir_hint,
    })
}

fn is_dotfile_path(tok: &str) -> bool {
    tok.starts_with('.') && tok.len() >= 3 && tok.as_bytes()[1].is_ascii_alphabetic()
}

/// `@path` imports in a Claude memory file (outside code), with line numbers.
fn claude_imports(content: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for line in md_lines(content).into_iter().filter(|l| !l.fenced) {
        let (_, prose) = split_inline(line.text);
        for seg in prose {
            for tok in seg.split_whitespace() {
                let Some(p) = tok.strip_prefix('@') else {
                    continue;
                };
                let p = clean_token(p);
                if p.is_empty()
                    || p.starts_with('~')
                    || p.starts_with('/')
                    || !(p.contains('/') || p.contains('.'))
                {
                    continue;
                }
                out.push((line.no, p.to_string()));
            }
        }
    }
    out
}

/// Mark files imported (recursively) from always-loaded `CLAUDE.md` files as always-loaded.
pub(crate) fn resolve_claude_imports(files: &mut [Scanned]) {
    let index: HashMap<String, usize> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.record.path.clone(), i))
        .collect();
    let mut queue: Vec<(usize, usize)> = files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.record.always_loaded && is_claude_memory(&f.record.path))
        .map(|(i, _)| (i, 0))
        .collect();
    while let Some((i, depth)) = queue.pop() {
        let Some(content) = &files[i].content else {
            continue;
        };
        let base = parent_dir(&files[i].record.path).to_string();
        let targets: Vec<usize> = claude_imports(content)
            .into_iter()
            .filter_map(|(_, p)| normalize(&base, &p))
            .filter_map(|p| index.get(&p).copied())
            .collect();
        for j in targets {
            if !files[j].record.always_loaded {
                files[j].record.always_loaded = true;
                if depth + 1 < rules::MAX_IMPORT_DEPTH {
                    queue.push((j, depth + 1));
                }
            }
        }
    }
}

/// `.gitignore` matchers from every scanned `.gitignore`, so generated paths (build output,
/// local env files) mentioned in instructions are not reported as dead.
struct Ignores(Vec<(String, Gitignore)>);

impl Ignores {
    fn new(root: &Path, files: &[Scanned]) -> Self {
        let mut out = Vec::new();
        for f in files
            .iter()
            .filter(|f| file_name(&f.record.path) == ".gitignore")
        {
            let dir = parent_dir(&f.record.path).to_string();
            let mut b = GitignoreBuilder::new(root.join(&dir));
            if b.add(root.join(&f.record.path)).is_none()
                && let Ok(gi) = b.build()
            {
                out.push((dir, gi));
            }
        }
        Ignores(out)
    }

    fn is_ignored(&self, rel: &str, is_dir: bool) -> bool {
        self.0.iter().any(|(dir, gi)| {
            let sub = if dir.is_empty() {
                Some(rel)
            } else {
                rel.strip_prefix(dir.as_str())
                    .and_then(|s| s.strip_prefix('/'))
            };
            sub.is_some_and(|s| {
                !s.is_empty() && gi.matched_path_or_any_parents(s, is_dir).is_ignore()
            })
        })
    }
}

struct Ctx<'a> {
    root: &'a Path,
    names: HashSet<&'a str>,
    ignores: Ignores,
}

impl Ctx<'_> {
    /// Whether a path mentioned in `from` exists (relative to the root or to `from`'s folder).
    fn path_exists(&self, from: &str, r: &PathRef) -> bool {
        if !r.path.contains('/') && self.names.contains(r.path.as_str()) {
            return true;
        }
        let base = parent_dir(from);
        let candidates = [normalize("", &r.path), normalize(base, &r.path)];
        candidates.iter().flatten().any(|c| {
            (!c.is_empty() && self.root.join(c).exists()) || self.ignores.is_ignored(c, r.dir_hint)
        })
    }
}

fn finding(rule: &str, path: &str, line: Option<usize>, message: String) -> DriftFinding {
    DriftFinding {
        rule: rule.to_string(),
        path: path.to_string(),
        line,
        message,
    }
}

fn dead_paths(ctx: &Ctx, path: &str, content: &str, out: &mut Vec<DriftFinding>) {
    let mut seen = HashSet::new();
    for line in md_lines(content).into_iter().filter(|l| !l.fenced) {
        let (code, prose) = split_inline(line.text);
        let mut refs: Vec<PathRef> = code
            .iter()
            .flat_map(|c| c.split_whitespace())
            .filter_map(path_candidate)
            .filter(|r| {
                !r.ambiguous || {
                    let first = r.path.split('/').next().unwrap_or("");
                    ctx.root.join(first).exists()
                }
            })
            .collect();
        // Markdown links: [text](target)
        for seg in &prose {
            let mut rest = *seg;
            while let Some(start) = rest.find("](") {
                rest = &rest[start + 2..];
                let end = rest.find([')', ' ']).unwrap_or(rest.len());
                let target = rest[..end].trim_matches(['<', '>']);
                let target = target.split(['#', '?']).next().unwrap_or("");
                if !target.is_empty() && !target.contains("://") && !target.starts_with("mailto:") {
                    refs.push(PathRef {
                        path: target
                            .trim_start_matches('/')
                            .trim_end_matches('/')
                            .to_string(),
                        dir_hint: target.ends_with('/'),
                        ambiguous: false,
                    });
                }
            }
        }
        for r in refs {
            if !r.path.is_empty() && !ctx.path_exists(path, &r) && seen.insert(r.path.clone()) {
                out.push(finding(
                    rules::DRIFT_DEAD_PATH,
                    path,
                    Some(line.no),
                    format!("Path does not exist: {}", r.path),
                ));
            }
        }
    }
}

fn dead_imports(ctx: &Ctx, path: &str, content: &str, out: &mut Vec<DriftFinding>) {
    let base = parent_dir(path);
    for (no, p) in claude_imports(content) {
        let exists = normalize(base, &p).is_some_and(|rel| ctx.root.join(rel).exists());
        if !exists {
            out.push(finding(
                rules::DRIFT_DEAD_IMPORT,
                path,
                Some(no),
                format!("Imported file does not exist: @{p}"),
            ));
        }
    }
}

/// Script/target names defined in the repo, for the stale-command check.
#[derive(Default)]
struct Commands {
    npm: Option<HashSet<String>>,
    make: Option<HashSet<String>>,
    just: Option<HashSet<String>>,
}

impl Commands {
    fn collect(files: &[Scanned]) -> Self {
        let mut c = Commands::default();
        for f in files.iter().filter(|f| f.record.kind != FileKind::Build) {
            let Some(content) = &f.content else { continue };
            let name = file_name(&f.record.path);
            if name == "package.json" {
                let set = c.npm.get_or_insert_with(HashSet::new);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(content)
                    && let Some(scripts) = json.get("scripts").and_then(|s| s.as_object())
                {
                    set.extend(scripts.keys().cloned());
                }
            } else if matches!(name, "Makefile" | "makefile" | "GNUmakefile")
                || name.ends_with(".mk")
            {
                let set = c.make.get_or_insert_with(HashSet::new);
                for line in content.lines() {
                    if line.starts_with([' ', '\t', '#']) {
                        continue;
                    }
                    let Some((head, tail)) = line.split_once(':') else {
                        continue;
                    };
                    if tail.starts_with('=') || head.contains('=') {
                        continue;
                    }
                    set.extend(
                        head.split_whitespace()
                            .filter(|t| !t.starts_with('.') && !t.contains(['%', '$']))
                            .map(str::to_string),
                    );
                }
            } else if matches!(name, "justfile" | "Justfile" | ".justfile") {
                let set = c.just.get_or_insert_with(HashSet::new);
                for line in content.lines() {
                    if line.starts_with([' ', '\t', '#', '[']) {
                        continue;
                    }
                    if let Some(rest) = line.strip_prefix("alias ") {
                        if let Some((alias, _)) = rest.split_once(":=") {
                            set.insert(alias.trim().to_string());
                        }
                        continue;
                    }
                    if line.contains(":=") {
                        continue;
                    }
                    if let Some((head, _)) = line.split_once(':')
                        && let Some(recipe) = head.split_whitespace().next()
                    {
                        set.insert(recipe.trim_start_matches('@').to_string());
                    }
                }
            }
        }
        c
    }
}

fn is_command_name(t: &str) -> bool {
    !t.is_empty()
        && !t.starts_with('-')
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || ":_-./".contains(c))
}

fn stale_commands(cmds: &Commands, path: &str, content: &str, out: &mut Vec<DriftFinding>) {
    let mut seen = HashSet::new();
    for line in md_lines(content) {
        let code = match (line.fenced, line.shell) {
            (true, true) => vec![line.text],
            (true, false) => continue,
            (false, _) => split_inline(line.text).0,
        };
        for text in code {
            let toks: Vec<&str> = text
                .split(|c: char| c.is_whitespace() || ";&|()`".contains(c))
                .map(|t| t.trim_matches(['"', '\'']))
                .filter(|t| !t.is_empty())
                .collect();
            for (i, tok) in toks.iter().enumerate() {
                let rest = &toks[i + 1..];
                let (kind, name, defined) = match *tok {
                    "npm" | "pnpm" | "yarn" | "bun" => {
                        let Some(run) = rest.iter().take(4).position(|t| *t == "run") else {
                            continue;
                        };
                        let Some(script) = rest[run + 1..].iter().find(|t| !t.starts_with('-'))
                        else {
                            continue;
                        };
                        (*tok, *script, &cmds.npm)
                    }
                    "make" | "just" => {
                        let Some(target) = rest
                            .iter()
                            .find(|t| !t.starts_with('-') && !t.contains('='))
                        else {
                            continue;
                        };
                        (
                            *tok,
                            *target,
                            if *tok == "make" {
                                &cmds.make
                            } else {
                                &cmds.just
                            },
                        )
                    }
                    _ => continue,
                };
                if !is_command_name(name) {
                    continue;
                }
                let (source, item) = match kind {
                    "make" => ("Makefile", "target"),
                    "just" => ("justfile", "recipe"),
                    _ => ("package.json", "script"),
                };
                let shown = if source == "package.json" {
                    format!("{kind} run {name}")
                } else {
                    format!("{kind} {name}")
                };
                let message = match defined {
                    None => format!("`{shown}`: no {source} found"),
                    Some(set) if !set.contains(name) => {
                        format!("`{shown}`: no {source} defines a \"{name}\" {item}")
                    }
                    Some(_) => continue,
                };
                if seen.insert(shown) {
                    out.push(finding(
                        rules::DRIFT_STALE_COMMAND,
                        path,
                        Some(line.no),
                        message,
                    ));
                }
            }
        }
    }
}

/// Tools/frameworks an instruction file may claim, and the package names that prove it.
const STACK: &[(&str, &[&str])] = &[
    ("Jest", &["jest"]),
    ("Vitest", &["vitest"]),
    ("Mocha", &["mocha"]),
    ("Playwright", &["playwright"]),
    ("Cypress", &["cypress"]),
    ("Prisma", &["prisma"]),
    ("Drizzle", &["drizzle-orm"]),
    ("TypeORM", &["typeorm"]),
    ("Sequelize", &["sequelize"]),
    ("Mongoose", &["mongoose"]),
    ("Tailwind", &["tailwindcss"]),
    ("ESLint", &["eslint"]),
    ("Prettier", &["prettier"]),
    ("Biome", &["@biomejs/biome"]),
    ("Webpack", &["webpack"]),
    ("Vite", &["vite"]),
    ("Next.js", &["\"next\""]),
    ("Nuxt", &["nuxt"]),
    ("SvelteKit", &["@sveltejs/kit"]),
    ("Redux", &["redux"]),
    ("Zustand", &["zustand"]),
    ("tRPC", &["@trpc/"]),
    ("NestJS", &["@nestjs/"]),
    ("Storybook", &["storybook"]),
    ("pytest", &["pytest"]),
    ("Django", &["django"]),
    ("Flask", &["flask"]),
    ("FastAPI", &["fastapi"]),
    ("SQLAlchemy", &["sqlalchemy"]),
    ("Pydantic", &["pydantic"]),
    ("Celery", &["celery"]),
    ("Streamlit", &["streamlit"]),
    ("PyTorch", &["torch"]),
    ("TensorFlow", &["tensorflow"]),
    ("mypy", &["mypy"]),
    ("Ruff", &["ruff"]),
    ("Tokio", &["tokio"]),
    ("Axum", &["axum"]),
    ("Actix", &["actix-web"]),
    ("Diesel", &["diesel"]),
    ("SQLx", &["sqlx"]),
    ("GORM", &["gorm.io/gorm"]),
];

const MANIFEST_NAMES: &[&str] = &[
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "Pipfile",
    "setup.py",
    "setup.cfg",
    "environment.yml",
    "go.mod",
    "Gemfile",
    "composer.json",
    "deno.json",
];

fn find_word(text: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

fn stale_stack(manifests: &str, path: &str, content: &str, out: &mut Vec<DriftFinding>) {
    for (keyword, packages) in STACK {
        if packages.iter().any(|p| manifests.contains(p)) {
            continue;
        }
        if let Some((no, _)) = content
            .lines()
            .enumerate()
            .find(|(_, l)| find_word(l, keyword))
        {
            out.push(finding(
                rules::DRIFT_STALE_STACK,
                path,
                Some(no + 1),
                format!(
                    "Mentions {keyword}, but no manifest declares {}",
                    packages[0].trim_matches('"')
                ),
            ));
        }
    }
}

fn normalized_lines(content: &str) -> BTreeSet<String> {
    md_lines(content)
        .into_iter()
        .filter(|l| !l.fenced)
        .map(|l| {
            let t = l
                .text
                .trim()
                .trim_start_matches(['-', '*', '>', '+'])
                .trim_start();
            let t = t
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches(['.', ')'])
                .trim();
            t.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .filter(|t| t.len() >= 25 && !t.starts_with('#'))
        .collect()
}

fn duplicate_instructions(
    files: &[&Scanned],
    out: &mut Vec<DriftFinding>,
    estimate_tokens: &impl Fn(&str) -> u64,
) {
    let sets: Vec<(&str, BTreeSet<String>)> = files
        .iter()
        .filter_map(|f| {
            Some((
                f.record.path.as_str(),
                normalized_lines(f.content.as_ref()?),
            ))
        })
        .collect();
    for (i, (a, la)) in sets.iter().enumerate() {
        for (b, lb) in &sets[i + 1..] {
            let shared: Vec<&String> = la.intersection(lb).collect();
            if shared.len() < rules::DUPLICATE_INSTRUCTION_MIN_LINES {
                continue;
            }
            let tokens: u64 = shared.iter().map(|l| estimate_tokens(l)).sum();
            let (only_a, only_b) = (la.len() - shared.len(), lb.len() - shared.len());
            let lines = |n: usize| format!("{n} line{}", if n == 1 { "" } else { "s" });
            let message = if only_a == 0 && only_b == 0 {
                let tip = if is_claude_memory(a) {
                    format!(", e.g. make this file just @{b}")
                } else if is_claude_memory(b) {
                    format!(", e.g. make {b} just @{a}")
                } else {
                    String::new()
                };
                format!(
                    "Same instructions as {b} ({}, ~{} tokens): keep one source of truth{tip}",
                    lines(shared.len()),
                    thousands(tokens)
                )
            } else {
                format!(
                    "Shares {} (~{} tokens) with {b}; {} only here and {} only in {b}, so the copies have drifted",
                    lines(shared.len()),
                    thousands(tokens),
                    lines(only_a),
                    lines(only_b)
                )
            };
            out.push(finding(
                rules::DRIFT_DUPLICATE_INSTRUCTIONS,
                a,
                None,
                message,
            ));
        }
    }
}

/// Run every drift check.
pub(crate) fn check(
    files: &[Scanned],
    root: &Path,
    always_loaded_tokens: u64,
    estimate_tokens: &impl Fn(&str) -> u64,
) -> Vec<DriftFinding> {
    let ctx = Ctx {
        root,
        names: files.iter().map(|f| file_name(&f.record.path)).collect(),
        ignores: Ignores::new(root, files),
    };
    let cmds = Commands::collect(files);
    let manifests: String = files
        .iter()
        .filter(|f| {
            let name = file_name(&f.record.path);
            f.record.kind != FileKind::Build
                && (MANIFEST_NAMES.contains(&name)
                    || (name.starts_with("requirements") && name.ends_with(".txt")))
        })
        .filter_map(|f| f.content.as_deref())
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();

    let mut out = Vec::new();
    let instructions: Vec<&Scanned> = files
        .iter()
        .filter(|f| f.record.kind == FileKind::AgentInstruction && f.content.is_some())
        .collect();
    for f in &instructions {
        let (path, content) = (f.record.path.as_str(), f.content.as_deref().unwrap_or(""));
        dead_paths(&ctx, path, content, &mut out);
        if is_claude_memory(path) {
            dead_imports(&ctx, path, content, &mut out);
        }
        if !manifests.is_empty() {
            stale_stack(&manifests, path, content, &mut out);
        }
    }
    for f in files.iter().filter(|f| {
        f.record.kind == FileKind::AgentInstruction
            || (is_readme(&f.record.path) && f.record.kind != FileKind::Build)
    }) {
        if let Some(content) = &f.content {
            stale_commands(&cmds, &f.record.path, content, &mut out);
        }
    }

    // Skills/commands under .claude/ and .devin/ are loaded on demand; compare the rest.
    let comparable: Vec<&Scanned> = instructions
        .iter()
        .copied()
        .filter(|f| !f.record.path.starts_with(".claude/") && !f.record.path.starts_with(".devin/"))
        .collect();
    duplicate_instructions(&comparable, &mut out, estimate_tokens);

    if always_loaded_tokens > rules::ALWAYS_LOADED_BUDGET
        && let Some(largest) = files
            .iter()
            .filter(|f| f.record.always_loaded)
            .max_by_key(|f| f.record.tokens)
    {
        out.push(finding(
            rules::DRIFT_ALWAYS_LOADED_BUDGET,
            &largest.record.path,
            None,
            format!(
                "Always-loaded instructions total ~{} tokens (budget ~{}), paid on every agent session; largest is this file (~{} tokens)",
                thousands(always_loaded_tokens),
                thousands(rules::ALWAYS_LOADED_BUDGET),
                thousands(largest.record.tokens)
            ),
        ));
    }

    out.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_path_candidates() {
        let yes = [
            "src/main.rs",
            "app/config.py:42",
            "AGENTS.md",
            "./scripts/run.sh",
            "docs/",
            ".env.example",
            ".github/workflows/ci.yml",
            "web/dist",
        ];
        for t in yes {
            assert!(path_candidate(t).is_some(), "{t}");
        }
        let no = [
            "https://example.com/a.md",
            "/opt/app/main.py",
            "~/.cargo/env",
            "@types/node",
            "Node.js",
            "v1.2",
            "<name>@<ver>",
            "path/to/file.md",
            "level_mode=\"excursion\"",
            "example.com/foo",
            "unittest",
            "-v",
        ];
        for t in no {
            assert!(path_candidate(t).is_none(), "{t}");
        }
        assert!(path_candidate("owner/repo").unwrap().ambiguous);
    }

    #[test]
    fn normalizes_paths() {
        assert_eq!(
            normalize("docs", "../src/a.rs").as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(normalize("", "./a/./b/").as_deref(), Some("a/b"));
        assert_eq!(normalize("", "../x"), None);
    }

    #[test]
    fn finds_claude_imports_outside_code() {
        let content = "See @docs/rules.md and @README.md\nmail me@x.com\n`@not/code.md`\n```\n@fenced.md\n```\n@user\n";
        let imports: Vec<_> = claude_imports(content)
            .into_iter()
            .map(|(_, p)| p)
            .collect();
        assert_eq!(imports, ["docs/rules.md", "README.md"]);
    }

    #[test]
    fn word_match() {
        assert!(find_word("Run tests with Jest.", "Jest"));
        assert!(!find_word("Use Vitest", "Vite"));
        assert!(find_word("Built on Next.js", "Next.js"));
    }
}
