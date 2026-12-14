//! Integration tests for dependency hygiene: undeclared imports, unused deps, import edges.

use std::fs;

use ctx_clean_core::{ScanOptions, scan};

fn report(files: &[(&str, &str)]) -> ctx_clean_core::Report {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files {
        let p = dir.path().join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
    }
    scan(dir.path(), &ScanOptions::default()).unwrap()
}

#[test]
fn undeclared_js_and_unused_deps() {
    let r = report(&[
        (
            "package.json",
            r#"{"name":"x","dependencies":{"react":"19","dayjs":"1","@types/react":"19"},"devDependencies":{"typescript":"5"}}"#,
        ),
        (
            "src/app.ts",
            "import React from \"react\";\nimport u from \"totally-undeclared\";\nimport h from \"./helper\";\n",
        ),
        ("src/helper.ts", "export const helper = 1;\n"),
    ]);
    let rules: Vec<_> = r
        .deps
        .iter()
        .map(|d| (d.rule.as_str(), d.package.as_str()))
        .collect();
    assert!(
        rules.contains(&("deps.undeclared", "totally-undeclared")),
        "{rules:?}"
    );
    assert!(rules.contains(&("deps.unused", "dayjs")), "{rules:?}");
    // Own package name, @types/* of imported deps, and known tooling are not flagged.
    assert!(!rules.iter().any(|(_, p)| *p == "x"), "{rules:?}");
    assert!(
        !rules.iter().any(|(_, p)| *p == "@types/react"),
        "{rules:?}"
    );
    assert!(!rules.iter().any(|(_, p)| *p == "typescript"), "{rules:?}");
    assert!(!rules.iter().any(|(_, p)| *p == "react"), "{rules:?}");
    // The resolved ./helper import makes the file referenced, so no orphan hit.
    let helper = r.files.iter().find(|f| f.path == "src/helper.ts").unwrap();
    assert!(
        !helper.receipt.iter().any(|l| l.rule == "noise.orphan.code"),
        "{:?}",
        helper.receipt
    );
}

#[test]
fn py_undeclared_and_unused() {
    let r = report(&[
        ("requirements.txt", "requests>=2\nflask\n"),
        (
            "app.py",
            "import os\nimport requests\nimport mystery_pkg\nfrom services import user_svc\n",
        ),
        ("services/__init__.py", ""),
        ("services/user_svc.py", "x = 1\n"),
    ]);
    let rules: Vec<_> = r
        .deps
        .iter()
        .map(|d| (d.rule.as_str(), d.package.as_str()))
        .collect();
    assert!(
        rules.contains(&("deps.undeclared", "mystery_pkg")),
        "{rules:?}"
    );
    assert!(rules.contains(&("deps.unused", "flask")), "{rules:?}");
    assert!(!rules.iter().any(|(_, p)| *p == "requests"), "{rules:?}");
    assert!(!rules.iter().any(|(_, p)| *p == "os"), "{rules:?}");
    let svc = r
        .files
        .iter()
        .find(|f| f.path == "services/user_svc.py")
        .unwrap();
    assert!(
        !svc.receipt.iter().any(|l| l.rule == "noise.orphan.code"),
        "{:?}",
        svc.receipt
    );
}

#[test]
fn pyproject_all_deps_extracted() {
    let r = report(&[
        (
            "pyproject.toml",
            "[project]\nname = \"x\"\ndependencies = [\"requests>=2\", \"flask\"]\n",
        ),
        ("app.py", "import requests\n"),
    ]);
    assert!(
        r.deps
            .iter()
            .any(|d| d.rule == "deps.unused" && d.package == "flask"),
        "{:?}",
        r.deps
    );
}

#[test]
fn no_manifest_no_undeclared_findings() {
    let r = report(&[("src/a.ts", "import x from \"anything\";\n")]);
    assert!(r.deps.is_empty(), "{:?}", r.deps);
}
