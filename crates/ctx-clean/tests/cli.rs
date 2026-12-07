use std::process::Command;

fn ctx_clean() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ctx-clean"))
}

#[test]
fn prints_version() {
    let out = ctx_clean().arg("--version").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("ctx-clean {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn prints_help_without_args() {
    let out = ctx_clean().output().unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("Usage: ctx-clean")
    );
}
