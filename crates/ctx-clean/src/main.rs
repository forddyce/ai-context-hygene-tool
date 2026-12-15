mod render;
mod server;
mod tui;

use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use ctx_clean_core::{
    ActionKind, ActionRequest, AgentKind, ClaudeTarget, Report, ScanOptions, Tier, actions, scan,
};

/// Find AI slop in your repo: token-heavy noise, stale docs, and context drift.
#[derive(Parser)]
#[command(name = "ctx-clean", version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct ScanArgs {
    /// Directory to scan.
    #[arg(default_value = ".")]
    path: PathBuf,
    /// Also scan files excluded by .gitignore (build output, caches, ...).
    #[arg(long)]
    include_ignored: bool,
    /// Print the full report as JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum AgentArg {
    /// .cursorignore
    Cursor,
    /// .aiderignore
    Aider,
    /// .aiignore
    Jetbrains,
    /// .geminiignore
    Gemini,
    /// permissions.deny Read(...) rules in .claude/settings*.json
    Claude,
    Windsurf,
    /// Write for every known agent.
    All,
}

impl AgentArg {
    fn expand(list: &[AgentArg]) -> Option<Vec<AgentKind>> {
        if list.is_empty() {
            return None;
        }
        if list.contains(&AgentArg::All) {
            return Some(AgentKind::ALL.to_vec());
        }
        Some(
            list.iter()
                .map(|a| match a {
                    AgentArg::Cursor => AgentKind::Cursor,
                    AgentArg::Aider => AgentKind::Aider,
                    AgentArg::Jetbrains => AgentKind::JetBrains,
                    AgentArg::Gemini => AgentKind::Gemini,
                    AgentArg::Claude => AgentKind::Claude,
                    AgentArg::Windsurf => AgentKind::Windsurf,
                    AgentArg::All => unreachable!(),
                })
                .collect(),
        )
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ClaudeTargetArg {
    /// .claude/settings.local.json (personal; the default).
    Local,
    /// .claude/settings.json (shared with the team).
    Shared,
}

#[derive(Args)]
struct ActionArgs {
    /// Paths to act on, relative to the repo root.
    #[arg(required = true)]
    paths: Vec<String>,
    /// Repo root to act on.
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Print the exact change list without touching anything.
    #[arg(long)]
    dry_run: bool,
    /// Apply without an interactive confirmation.
    #[arg(long)]
    yes: bool,
    /// Print the result as JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum FailOn {
    /// Fail if any file is "Safe to clean".
    Safe,
    /// Fail if any file is "Safe to clean" or "Review first".
    Review,
    /// Fail if there are any context drift findings.
    Drift,
    /// Fail if there are any dependency hygiene findings.
    Deps,
}

#[derive(Subcommand)]
enum Command {
    /// Report token usage: totals, always-loaded tokens, top files, and breakdown by kind.
    Scan {
        #[command(flatten)]
        args: ScanArgs,
        /// Number of top files and directories to list.
        #[arg(long, default_value_t = 10)]
        top: usize,
    },
    /// Score files for noise and print findings with their scoring receipts.
    Check {
        #[command(flatten)]
        args: ScanArgs,
        /// Exit with code 1 if this condition is met (for CI). Can be repeated.
        #[arg(long, value_enum)]
        fail_on: Vec<FailOn>,
    },
    #[command(about = "Browse findings, receipts, and safe actions in an interactive terminal")]
    Tui {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        include_ignored: bool,
    },
    /// Open the local web UI (served on 127.0.0.1 only) for a bird's-eye view.
    Ui {
        /// Directory to scan.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Also scan files excluded by .gitignore (build output, caches, ...).
        #[arg(long)]
        include_ignored: bool,
        /// Port to listen on (default: a random free port).
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Print the URL instead of opening a browser.
        #[arg(long)]
        no_open: bool,
    },
    /// Add paths to each detected agent's ignore mechanism (files stay on disk).
    Ignore {
        #[command(flatten)]
        args: ActionArgs,
        /// Agents to write for (default: auto-detect). Repeatable, or comma-separated; `all` writes all.
        #[arg(long, value_enum, value_delimiter = ',')]
        agent: Vec<AgentArg>,
        /// Which Claude settings file gets the deny rules.
        #[arg(long, value_enum, default_value = "local")]
        claude_target: ClaudeTargetArg,
    },
    /// Move paths into .ctx-archive/ (auto-added to .gitignore). Reversible.
    Archive {
        #[command(flatten)]
        args: ActionArgs,
    },
    /// Move paths to the OS trash. Reversible via the OS trash.
    Trash {
        #[command(flatten)]
        args: ActionArgs,
    },
    /// Undo a previous action (or list action history).
    Restore {
        /// Manifest entry id to undo (default: all entries not yet undone).
        id: Option<String>,
        /// Repo root to act on.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// List action history instead of restoring.
        #[arg(long)]
        list: bool,
        /// Print the result as JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        // Output piped into e.g. `head` that exits early: not an error.
        Err(e)
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn report(args: &ScanArgs) -> anyhow::Result<Report> {
    scan(
        &args.path,
        &ScanOptions {
            include_ignored: args.include_ignored,
        },
    )
}

fn write_json(out: &mut impl Write, report: &Report) -> anyhow::Result<()> {
    serde_json::to_writer_pretty(&mut *out, report)?;
    writeln!(out)?;
    Ok(())
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    if let Command::Ui {
        path,
        include_ignored,
        port,
        no_open,
    } = cli.command
    {
        tokio::runtime::Runtime::new()?.block_on(server::serve(server::ServeOptions {
            root: path,
            scan: ScanOptions { include_ignored },
            port,
            open: !no_open,
        }))?;
        return Ok(ExitCode::SUCCESS);
    }

    if let Command::Tui {
        path,
        include_ignored,
    } = cli.command
    {
        tui::run(&path, ScanOptions { include_ignored })?;
        return Ok(ExitCode::SUCCESS);
    }

    let mut out = io::stdout().lock();
    match cli.command {
        Command::Ui { .. } | Command::Tui { .. } => unreachable!("handled above"),
        Command::Scan { args, top } => {
            let report = report(&args)?;
            if args.json {
                write_json(&mut out, &report)?;
            } else {
                render::scan_summary(&mut out, &report, top)?;
            }
        }
        Command::Check { args, fail_on } => {
            let report = report(&args)?;
            if args.json {
                write_json(&mut out, &report)?;
            } else {
                render::check_summary(&mut out, &report)?;
            }
            let failed = fail_on.iter().any(|f| match f {
                FailOn::Safe => !report.findings(Tier::Safe).is_empty(),
                FailOn::Review => !report.findings(Tier::Review).is_empty(),
                FailOn::Drift => !report.drift.is_empty(),
                FailOn::Deps => !report.deps.is_empty(),
            });
            if failed {
                return Ok(ExitCode::from(1));
            }
        }
        Command::Ignore {
            args,
            agent,
            claude_target,
        } => run_action_cmd(
            &mut out,
            ActionKind::Ignore,
            args,
            Some(agent),
            match claude_target {
                ClaudeTargetArg::Local => ClaudeTarget::Local,
                ClaudeTargetArg::Shared => ClaudeTarget::Shared,
            },
        )?,
        Command::Archive { args } => run_action_cmd(
            &mut out,
            ActionKind::Archive,
            args,
            None,
            ClaudeTarget::Local,
        )?,
        Command::Trash { args } => {
            run_action_cmd(&mut out, ActionKind::Trash, args, None, ClaudeTarget::Local)?
        }
        Command::Restore {
            id,
            root,
            list,
            json,
        } => {
            if list {
                let m = actions::list_manifest(&root)?;
                if json {
                    serde_json::to_writer_pretty(&mut out, &m)?;
                    writeln!(out)?;
                } else {
                    render::manifest_list(&mut out, &m)?;
                }
            } else {
                let outcome = actions::restore(&root, id.as_deref())?;
                if json {
                    serde_json::to_writer_pretty(&mut out, &outcome)?;
                    writeln!(out)?;
                } else {
                    render::restore_outcome(&mut out, &outcome)?;
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Preview an action, confirm (unless --yes/--dry-run), then apply.
fn run_action_cmd(
    out: &mut impl Write,
    kind: ActionKind,
    args: ActionArgs,
    agents: Option<Vec<AgentArg>>,
    claude_target: ClaudeTarget,
) -> anyhow::Result<()> {
    let mut req = ActionRequest {
        action: kind,
        paths: args.paths,
        agents: agents.and_then(|a| AgentArg::expand(&a)),
        claude_target,
        dry_run: true,
    };
    // Always plan first so the user sees the exact change list.
    let plan = actions::run_action(&args.root, &req)?;
    if args.dry_run {
        if args.json {
            serde_json::to_writer_pretty(&mut *out, &plan)?;
            writeln!(out)?;
        } else {
            render::action_plan(&mut *out, &plan, true)?;
        }
        return Ok(());
    }
    render::action_plan(&mut *out, &plan, false)?;
    if plan.changes.is_empty() {
        return Ok(());
    }
    if !args.yes {
        if !io::stdin().is_terminal() {
            anyhow::bail!("not a terminal: re-run with --yes to apply, or --dry-run to preview");
        }
        write!(out, "Apply {} change(s)? [y/N] ", plan.changes.len())?;
        out.flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim(), "y" | "Y" | "yes") {
            writeln!(out, "Aborted; nothing changed.")?;
            return Ok(());
        }
    }
    req.dry_run = false;
    let outcome = actions::run_action(&args.root, &req)?;
    if args.json {
        serde_json::to_writer_pretty(&mut *out, &outcome)?;
        writeln!(out)?;
    } else {
        render::action_outcome(&mut *out, &outcome)?;
    }
    Ok(())
}
