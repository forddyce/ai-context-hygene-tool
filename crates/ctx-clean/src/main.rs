use clap::{CommandFactory, Parser};

/// Find AI slop in your repo: token-heavy noise, stale docs, and context drift.
#[derive(Parser)]
#[command(name = "ctx-clean", version, about)]
struct Cli {}

fn main() -> anyhow::Result<()> {
    let _cli = Cli::parse();
    Cli::command().print_help()?;
    Ok(())
}
