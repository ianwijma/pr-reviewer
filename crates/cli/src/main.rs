//! `prr` command line. Only `--version` for now; commands come in later tasks.

#[allow(dead_code)] // served by the server command in T5
mod ui;

use clap::Parser;

/// Bulk pull request review in your browser.
#[derive(Parser)]
#[command(name = "prr", version, about)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}
