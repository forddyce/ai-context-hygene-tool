mod render;

use std::io::{self, Write};
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use ctx_clean_core::{ScanOptions, scan};

/// Find AI slop in your repo: token-heavy noise, stale docs, and context drift.
#[derive(Parser)]
#[command(name = "ctx-clean", version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Report token usage: totals, always-loaded tokens, top files, and breakdown by kind.
    Scan {
        /// Directory to scan.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Also scan files excluded by .gitignore (build output, caches, ...).
        #[arg(long)]
        include_ignored: bool,
        /// Print the full report as JSON.
        #[arg(long)]
        json: bool,
        /// Number of top files to list.
        #[arg(long, default_value_t = 10)]
        top: usize,
    },
}

fn main() -> anyhow::Result<()> {
    match run(Cli::parse()) {
        // Output piped into e.g. `head` that exits early: not an error.
        Err(e)
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe) =>
        {
            Ok(())
        }
        other => other,
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Scan {
            path,
            include_ignored,
            json,
            top,
        } => {
            let report = scan(&path, &ScanOptions { include_ignored })?;
            let mut out = io::stdout().lock();
            if json {
                serde_json::to_writer_pretty(&mut out, &report)?;
                writeln!(out)?;
            } else {
                render::scan_summary(&mut out, &report, top)?;
            }
        }
    }
    Ok(())
}
