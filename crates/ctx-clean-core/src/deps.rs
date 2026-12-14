//! Local dependency hygiene: import parsing (JS/TS, Python), undeclared imports,
//! and unused declared dependencies. No network — everything is compared against
//! the repo's own manifests.
//!
//! The resolved local imports are also returned so the noise scorer can use real
//! import-graph edges instead of relying only on name matching.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;

use crate::scan::Scanned;

/// JS/TS-family extensions whose contents are searched for import specifiers.
/// `.svelte`/`.vue`/`.astro` are included because their `<script>` blocks hold
/// ordinary imports; the line-based extractor finds them without a parser.
const JS_EXTS: &[&str] = &[
    "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "svelte", "vue", "astro",
];
const PY_EXTS: &[&str] = &["py", "pyi"];

/// Extensions tried when a relative JS/TS specifier has no extension.
const JS_RESOLVE_EXTS: &[&str] = &[
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts", "json", "d.ts",
];

/// Node.js core modules (and the `node:` prefix) never need a manifest entry.
const NODE_BUILTINS: &[&str] = &[
    "assert",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "domain",
    "events",
    "fs",
    "http",
    "http2",
    "https",
    "inspector",
    "module",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "repl",
    "stream",
    "string_decoder",
    "sys",
    "timers",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "v8",
    "vm",
    "worker_threads",
    "zlib",
];

/// Declared packages that are used by tooling rather than imported directly
/// (frameworks' toolchains, test runners, linters, bundlers, type stubs).
const KNOWN_TOOLING: &[&str] = &[
    "@eslint/eslintrc",
    "@sveltejs/vite-plugin-svelte",
    "@testing-library/jest-dom",
    "@testing-library/react",
    "@tsconfig/svelte",
    "@types/node",
    "@typescript-eslint/eslint-plugin",
    "@typescript-eslint/parser",
    "@vitejs/plugin-react",
    "@vitest/coverage-v8",
    "babel-jest",
    "browserslist",
    "commitlint",
    "concurrently",
    "cross-env",
    "cypress",
    "esbuild",
    "eslint",
    "eslint-config-prettier",
    "eslint-plugin-prettier",
    "eslint-plugin-react",
    "husky",
    "jest",
    "lint-staged",
    "nodemon",
    "npm-run-all",
    "playwright",
    "postcss",
    "prettier",
    "pretty-quick",
    "rollup",
    "serve",
    "source-map-explorer",
    "stylelint",
    "svelte-check",
    "tailwindcss",
    "ts-jest",
    "ts-node",
    "tsup",
    "turbo",
    "typescript",
    "vite",
    "vitest",
    "wait-on",
    "webpack",
];

/// Python standard-library module names (current 3.x set, kept alphabetically).
const PY_STDLIB: &[&str] = &[
    "__future__",
    "_thread",
    "abc",
    "aifc",
    "argparse",
    "array",
    "ast",
    "asynchat",
    "asyncio",
    "asyncore",
    "atexit",
    "audioop",
    "base64",
    "bdb",
    "binascii",
    "bisect",
    "builtins",
    "bz2",
    "calendar",
    "cgi",
    "cgitb",
    "chunk",
    "cmath",
    "cmd",
    "code",
    "codecs",
    "codeop",
    "collections",
    "colorsys",
    "compileall",
    "concurrent",
    "configparser",
    "contextlib",
    "contextvars",
    "copy",
    "copyreg",
    "cProfile",
    "crypt",
    "csv",
    "ctypes",
    "curses",
    "dataclasses",
    "datetime",
    "dbm",
    "decimal",
    "difflib",
    "dis",
    "distutils",
    "doctest",
    "email",
    "encodings",
    "enum",
    "errno",
    "faulthandler",
    "fcntl",
    "filecmp",
    "fileinput",
    "fnmatch",
    "fractions",
    "ftplib",
    "functools",
    "gc",
    "getopt",
    "getpass",
    "gettext",
    "glob",
    "graphlib",
    "grp",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "idlelib",
    "imaplib",
    "importlib",
    "inspect",
    "io",
    "ipaddress",
    "itertools",
    "json",
    "keyword",
    "linecache",
    "locale",
    "logging",
    "lzma",
    "mailbox",
    "mailcap",
    "marshal",
    "math",
    "mimetypes",
    "mmap",
    "modulefinder",
    "multiprocessing",
    "netrc",
    "nis",
    "nntplib",
    "numbers",
    "operator",
    "optparse",
    "os",
    "ossaudiodev",
    "pathlib",
    "pdb",
    "pickle",
    "pickletools",
    "pipes",
    "pkgutil",
    "platform",
    "plistlib",
    "poplib",
    "posix",
    "pprint",
    "profile",
    "pstats",
    "pty",
    "pwd",
    "py_compile",
    "pyclbr",
    "pydoc",
    "queue",
    "quopri",
    "random",
    "re",
    "readline",
    "reprlib",
    "resource",
    "rlcompleter",
    "runpy",
    "sched",
    "secrets",
    "select",
    "selectors",
    "shelve",
    "shlex",
    "shutil",
    "signal",
    "site",
    "smtplib",
    "sndhdr",
    "socket",
    "socketserver",
    "spwd",
    "sqlite3",
    "ssl",
    "stat",
    "statistics",
    "string",
    "stringprep",
    "struct",
    "subprocess",
    "sunau",
    "symtable",
    "sys",
    "sysconfig",
    "syslog",
    "tabnanny",
    "tarfile",
    "telnetlib",
    "tempfile",
    "termios",
    "test",
    "textwrap",
    "threading",
    "time",
    "timeit",
    "tkinter",
    "token",
    "tokenize",
    "tomllib",
    "trace",
    "traceback",
    "tracemalloc",
    "tty",
    "turtle",
    "turtledemo",
    "types",
    "typing",
    "typing_extensions",
    "unicodedata",
    "unittest",
    "urllib",
    "uu",
    "uuid",
    "venv",
    "warnings",
    "wave",
    "weakref",
    "webbrowser",
    "winreg",
    "winsound",
    "wsgiref",
    "xdrlib",
    "xml",
    "xmlrpc",
    "zipapp",
    "zipfile",
    "zipimport",
    "zlib",
    "zoneinfo",
];

/// An advisory dependency finding (like drift: no score, no cleanup action).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DepFinding {
    /// `deps.undeclared` or `deps.unused`.
    pub rule: String,
    /// The imported or declared package name.
    pub package: String,
    /// Manifest that declares it (`deps.unused` only).
    pub manifest: Option<String>,
    /// Files importing it, capped (`deps.undeclared` only).
    pub imported_by: Vec<String>,
    pub message: String,
}

/// Per scanned file: whether some import statement resolves to it.
pub struct ImportEdges {
    pub imported: Vec<bool>,
}

fn ext_of(path: &str) -> &str {
    path.rsplit_once('.').map(|(_, e)| e).unwrap_or("")
}

fn is_js(path: &str) -> bool {
    JS_EXTS.contains(&ext_of(path))
}

fn is_py(path: &str) -> bool {
    PY_EXTS.contains(&ext_of(path))
}

/// Byte index of keyword `kw` used as a word (not inside an identifier like
/// `dead_import` or `transform`). `None` if it only appears inside identifiers.
fn find_keyword(line: &str, kw: &str) -> Option<usize> {
    line.match_indices(kw).find_map(|(pos, _)| {
        let before_ok = pos == 0
            || !matches!(line.as_bytes()[pos - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'$');
        let after = pos + kw.len();
        let after_ok = after >= line.len()
            || !matches!(line.as_bytes()[after], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'$')
            || line.as_bytes()[after] == b'(';
        (before_ok && after_ok).then_some(pos)
    })
}

/// Extract import specifiers from JS/TS-family source text.
fn js_imports(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        // `import x from "spec"`, `export x from "spec"`, `import "spec"`,
        // `require("spec")`, `import("spec")`.
        let rest = if let Some(pos) = find_keyword(line, "from") {
            &line[pos + 4..]
        } else if let Some(pos) = find_keyword(line, "import") {
            let after = &line[pos + 6..];
            if after.trim_start().starts_with('(') {
                after.trim_start()
            } else {
                after
            }
        } else if let Some(pos) = find_keyword(line, "require") {
            &line[pos + 7..]
        } else {
            continue;
        };
        for (i, c) in rest.char_indices() {
            match c {
                '"' | '\'' | '`' => {
                    if let Some(end) = rest[i + 1..].find(c) {
                        out.push(rest[i + 1..i + 1 + end].to_string());
                    }
                    break;
                }
                ' ' | '\t' | '(' => {}
                _ => break,
            }
        }
    }
    out
}

/// Extract top-level module names from Python source (`import a.b`, `from a.b import c`).
/// Relative imports are returned with a leading `./` marker per parent hop.
fn py_imports(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        let line = line.split('#').next().unwrap_or("");
        let mut words = line.split_whitespace();
        match words.next() {
            Some("import") => {
                for w in words.next().unwrap_or("").split(',') {
                    let w = w.trim();
                    if !w.is_empty() {
                        out.push(w.to_string());
                    }
                }
            }
            Some("from") => {
                if let Some(module) = words.next() {
                    out.push(module.to_string());
                }
            }
            _ => {}
        }
    }
    out
}

/// The package name for a non-relative JS/TS specifier (`@scope/pkg/...` keeps two parts).
fn js_package(spec: &str) -> Option<String> {
    if spec.starts_with('.') || spec.starts_with('/') || spec.starts_with("node:") {
        return None;
    }
    let mut parts = spec.split('/');
    let name = match parts.next()? {
        s if s.starts_with('@') => format!("{s}/{}", parts.next()?),
        s => s.to_string(),
    };
    if name.is_empty() { None } else { Some(name) }
}

/// Resolve a relative specifier (`./a`, `../a`) to repo-relative candidate paths.
fn resolve_relative(importer: &str, spec: &str) -> Vec<String> {
    let mut dir: Vec<&str> = importer
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("")
        .split('/')
        .collect();
    if dir.len() == 1 && dir[0].is_empty() {
        dir.clear();
    }
    let mut tail = spec;
    if let Some(rest) = tail.strip_prefix('/') {
        return vec![rest.to_string()];
    }
    while let Some(rest) = tail.strip_prefix("./") {
        tail = rest;
    }
    while let Some(rest) = tail.strip_prefix("../") {
        tail = rest;
        dir.pop();
    }
    let mut base = dir.join("/");
    if !base.is_empty() {
        base.push('/');
    }
    base.push_str(tail);
    vec![base]
}

/// Try a specifier stem against the known file index using index-file and
/// extension conventions; returns matching repo paths.
fn expand_candidates(stem: &str, index: &HashMap<String, usize>) -> Vec<usize> {
    let mut hits = Vec::new();
    if let Some(&i) = index.get(stem) {
        hits.push(i);
    }
    for ext in JS_RESOLVE_EXTS {
        if let Some(&i) = index.get(&format!("{stem}.{ext}")) {
            hits.push(i);
        }
    }
    for ext in JS_RESOLVE_EXTS {
        if let Some(&i) = index.get(&format!("{stem}/index.{ext}")) {
            hits.push(i);
        }
    }
    hits
}

/// Python module `a.b` relative to `importer`'s directory; `n` parent hops for `from .`.
fn resolve_py(
    importer: &str,
    module: &str,
    parents: usize,
    index: &HashMap<String, usize>,
) -> Vec<usize> {
    let mut hits = Vec::new();
    let mut dir: Vec<&str> = importer
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("")
        .split('/')
        .collect();
    if dir.len() == 1 && dir[0].is_empty() {
        dir.clear();
    }
    for _ in 0..parents.saturating_sub(1) {
        dir.pop();
    }
    let dotted = module.trim_start_matches('.');
    if dotted.is_empty() {
        return hits;
    }
    let mut stem = dir.join("/");
    if !stem.is_empty() {
        stem.push('/');
    }
    stem.push_str(&dotted.replace('.', "/"));
    for cand in [
        format!("{stem}.py"),
        format!("{stem}.pyi"),
        format!("{stem}/__init__.py"),
        format!("{stem}/__init__.pyi"),
    ] {
        if let Some(&i) = index.get(&cand) {
            hits.push(i);
        }
    }
    // `import pkg.mod` from anywhere in the repo also reaches top-level packages.
    if hits.is_empty() && parents <= 1 {
        let stem = dotted.replace('.', "/");
        for cand in [
            format!("{stem}.py"),
            format!("{stem}/__init__.py"),
            format!("src/{stem}.py"),
            format!("src/{stem}/__init__.py"),
        ] {
            if let Some(&i) = index.get(&cand) {
                hits.push(i);
            }
        }
    }
    hits
}

fn normalize_py_dep(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

/// Distribution name -> importable module name(s) for the common cases where
/// they differ (PyPI names don't have to match import names).
fn py_module_names(dist: &str) -> Vec<String> {
    let base = match dist {
        "beautifulsoup4" => "bs4",
        "grpcio" => "grpc",
        "opencv-python" | "opencv-python-headless" => "cv2",
        "pillow" => "pil",
        "protobuf" => "google",
        "psycopg2-binary" | "psycopg2" => "psycopg2",
        "pyyaml" => "yaml",
        "scikit-learn" | "sklearn" => "sklearn",
        "python-dateutil" => "dateutil",
        "python-dotenv" => "dotenv",
        "python-jose" => "jose",
        "attrs" => "attr",
        "zope-interface" => "zope",
        _ => dist,
    };
    vec![base.to_string(), base.replace('-', "_")]
}

/// Declared dependency names per ecosystem across all manifests in the repo.
#[derive(Default)]
struct Declared {
    /// package name -> manifest path (first seen).
    npm: BTreeMap<String, String>,
    /// `name` fields — importable by siblings in a workspace, but not "unused deps".
    npm_names: BTreeSet<String>,
    /// normalized name -> manifest path.
    py: BTreeMap<String, String>,
}

fn parse_package_json(content: &str, manifest_path: &str, declared: &mut Declared) {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(content) else {
        return;
    };
    for key in [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ] {
        if let Some(map) = json.get(key).and_then(|v| v.as_object()) {
            for name in map.keys() {
                declared
                    .npm
                    .entry(name.clone())
                    .or_insert_with(|| manifest_path.to_string());
            }
        }
    }
    // Workspace/package names are importable by siblings, but not flaggable deps.
    if let Some(name) = json.get("name").and_then(|v| v.as_str()) {
        declared.npm_names.insert(name.to_string());
    }
}

/// Minimal extraction of requirement names from pyproject `[project]` arrays —
/// good enough for the common case without a TOML parser.
fn parse_pyproject(content: &str, manifest_path: &str, declared: &mut Declared) {
    let mut in_deps = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("dependencies") || in_deps {
            let mut rest = line;
            while let Some(start) = rest.find(['"', '\'']) {
                let q = rest.as_bytes()[start] as char;
                let Some(end) = rest[start + 1..].find(q) else {
                    break;
                };
                let req = rest[start + 1..start + 1 + end].trim();
                let name: String = req
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    .collect();
                if !name.is_empty() {
                    declared
                        .py
                        .entry(normalize_py_dep(&name))
                        .or_insert_with(|| manifest_path.to_string());
                }
                rest = &rest[start + 1 + end + 1..];
            }
        }
        if line.starts_with("dependencies") {
            in_deps = !line.contains(']');
        } else if in_deps && line.contains(']') {
            in_deps = false;
        }
    }
}

fn parse_requirements(content: &str, manifest_path: &str, declared: &mut Declared) {
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('-') {
            continue;
        }
        let name: String = line
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if !name.is_empty() {
            declared
                .py
                .entry(normalize_py_dep(&name))
                .or_insert_with(|| manifest_path.to_string());
        }
    }
}

/// Whether a declared npm package is plausibly consumed by config/tooling rather
/// than an import: name appears in a config file or package.json scripts text.
fn used_without_import(package: &str, files: &[Scanned], manifest_name: &str) -> bool {
    for f in files {
        let p = &f.record.path;
        if p == manifest_name {
            continue;
        }
        let name = p.rsplit('/').next().unwrap_or(p);
        let is_config = name.contains(".config.")
            || manifest_name
                .rsplit_once('/')
                .is_some_and(|(_, n)| name == n)
            || matches!(
                name,
                "vite.config.ts"
                    | "vitest.config.ts"
                    | "jest.config.js"
                    | "eslint.config.js"
                    | "tailwind.config.js"
                    | "tailwind.config.ts"
                    | "postcss.config.js"
            )
            || name.ends_with(".config.js")
            || name.ends_with(".config.ts")
            || name.ends_with(".config.json")
            || name == ".eslintrc"
            || name == ".babelrc"
            || name == "tsconfig.json";
        if is_config && f.content.as_deref().is_some_and(|c| c.contains(package)) {
            return true;
        }
    }
    false
}

/// Scan `files` (sorted by path) and return dependency findings plus the
/// per-file import edges for the noise scorer.
pub(crate) fn analyze(files: &[Scanned]) -> (Vec<DepFinding>, ImportEdges) {
    let index: HashMap<String, usize> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.record.path.clone(), i))
        .collect();
    let mut declared = Declared::default();
    let mut imported = vec![false; files.len()];
    // package name -> files importing it.
    let mut js_used: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut py_used: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for f in files {
        let path = f.record.path.clone();
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        let content = f.content.clone();
        match (name.as_str(), content.as_deref()) {
            ("package.json", Some(c)) => parse_package_json(c, &path, &mut declared),
            ("pyproject.toml", Some(c)) => parse_pyproject(c, &path, &mut declared),
            (n, Some(c)) if n.starts_with("requirements") && n.ends_with(".txt") => {
                parse_requirements(c, &path, &mut declared);
            }
            _ => {}
        }
        let Some(content) = content else { continue };
        if is_js(&path) {
            for spec in js_imports(&content) {
                let spec = spec.trim();
                if spec.is_empty() {
                    continue;
                }
                if spec.starts_with("node:") {
                    continue;
                }
                match js_package(spec) {
                    Some(pkg) => {
                        js_used.entry(pkg).or_default().insert(path.clone());
                    }
                    None => {
                        for stem in resolve_relative(&path, spec) {
                            for i in expand_candidates(&stem, &index) {
                                imported[i] = true;
                            }
                        }
                    }
                }
            }
        } else if is_py(&path) {
            for module in py_imports(&content) {
                let parents = module.chars().take_while(|&c| c == '.').count();
                if parents > 0 || module.starts_with('.') {
                    for i in resolve_py(&path, &module, parents.max(1), &index) {
                        imported[i] = true;
                    }
                    continue;
                }
                let top = module.split('.').next().unwrap_or("");
                if top.is_empty() || PY_STDLIB.contains(&top) {
                    continue;
                }
                let edges = resolve_py(&path, &module, 0, &index);
                if !edges.is_empty() {
                    for i in edges {
                        imported[i] = true;
                    }
                    continue;
                }
                py_used
                    .entry(top.to_string())
                    .or_default()
                    .insert(path.clone());
            }
        }
    }

    let mut findings = Vec::new();

    if !declared.npm.is_empty() {
        for (pkg, importers) in &js_used {
            if !declared.npm.contains_key(pkg)
                && !declared.npm_names.contains(pkg)
                && !NODE_BUILTINS.contains(&pkg.as_str())
            {
                findings.push(DepFinding {
                    rule: "deps.undeclared".to_string(),
                    package: pkg.clone(),
                    manifest: None,
                    imported_by: importers.iter().take(5).cloned().collect(),
                    message: format!(
                        "imported by {} file(s) but not declared in any package.json",
                        importers.len()
                    ),
                });
            }
        }
    }
    // module name -> normalized dist name, for every declared Python dep.
    let py_modules: BTreeMap<String, ()> = declared
        .py
        .keys()
        .flat_map(|d| py_module_names(d))
        .map(|m| (m.to_ascii_lowercase(), ()))
        .collect();
    if !declared.py.is_empty() {
        for (pkg, importers) in &py_used {
            if !py_modules.contains_key(&pkg.to_ascii_lowercase()) {
                findings.push(DepFinding {
                    rule: "deps.undeclared".to_string(),
                    package: pkg.clone(),
                    manifest: None,
                    imported_by: importers.iter().take(5).cloned().collect(),
                    message: format!(
                        "imported by {} file(s) but not declared in a manifest (pyproject.toml/requirements*.txt)",
                        importers.len()
                    ),
                });
            }
        }
    }

    let all_js: HashSet<&str> = js_used.keys().map(|s| s.as_str()).collect();
    for (pkg, manifest) in &declared.npm {
        // `@types/foo` is used whenever `foo` (or the runtime package) is imported.
        let types_pair = pkg
            .strip_prefix("@types/")
            .is_some_and(|base| all_js.contains(base) || declared.npm.contains_key(base));
        if all_js.contains(pkg.as_str())
            || types_pair
            || KNOWN_TOOLING.contains(&pkg.as_str())
            || used_without_import(pkg, files, manifest)
        {
            continue;
        }
        findings.push(DepFinding {
            rule: "deps.unused".to_string(),
            package: pkg.clone(),
            manifest: Some(manifest.clone()),
            imported_by: Vec::new(),
            message: format!("declared in {manifest} but no JS/TS file imports it"),
        });
    }
    let all_py: HashSet<String> = py_used.keys().map(|m| m.to_ascii_lowercase()).collect();
    for (pkg, manifest) in &declared.py {
        let imported_as_module = py_module_names(pkg)
            .iter()
            .any(|m| all_py.contains(&m.to_ascii_lowercase()));
        if imported_as_module {
            continue;
        }
        findings.push(DepFinding {
            rule: "deps.unused".to_string(),
            package: pkg.clone(),
            manifest: Some(manifest.clone()),
            imported_by: Vec::new(),
            message: format!("declared in {manifest} but no Python file imports a matching module"),
        });
    }

    findings.sort_by(|a, b| a.rule.cmp(&b.rule).then_with(|| a.package.cmp(&b.package)));
    (findings, ImportEdges { imported })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_import_specifiers() {
        let code = r#"
import x from "react";
import y from 'lodash-es';
import { a } from `@scope/pkg/sub`;
export * from "./util";
const z = require("chalk");
const w = await import("fs/promises");
import "./side-effect.css";
import "node:path";
"#;
        let specs = js_imports(code);
        assert!(specs.contains(&"react".to_string()));
        assert!(specs.contains(&"lodash-es".to_string()));
        assert!(specs.contains(&"@scope/pkg/sub".to_string()));
        assert!(specs.contains(&"./util".to_string()));
        assert!(specs.contains(&"chalk".to_string()));
        assert!(specs.contains(&"fs/promises".to_string()));
        assert!(specs.contains(&"./side-effect.css".to_string()));
    }

    #[test]
    fn py_import_modules() {
        let code = "import os\nimport pandas as pd\nfrom pkg.sub import f\nfrom . import local\nfrom ..pkg import up\n";
        let mods = py_imports(code);
        assert_eq!(mods, ["os", "pandas", "pkg.sub", ".", "..pkg"]);
    }

    #[test]
    fn package_names() {
        assert_eq!(js_package("react"), Some("react".into()));
        assert_eq!(js_package("@scope/pkg/sub"), Some("@scope/pkg".into()));
        assert_eq!(js_package("./x"), None);
        assert_eq!(js_package("node:fs"), None);
    }
}
