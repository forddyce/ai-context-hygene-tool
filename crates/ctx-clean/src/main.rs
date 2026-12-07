mod render;
mod server;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use ctx_clean_core::{Report, ScanOptions, Tier, scan};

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

#[derive(Clone, Copy, ValueEnum)]
enum FailOn {
    /// Fail if any file is "Safe to clean".
    Safe,
    /// Fail if any file is "Safe to clean" or "Review first".
    Review,
    /// Fail if there are any context drift findings.
    Drift,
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

    let mut out = io::stdout().lock();
    match cli.command {
        Command::Ui { .. } => unreachable!("handled above"),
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
            });
            if failed {
                return Ok(ExitCode::from(1));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
