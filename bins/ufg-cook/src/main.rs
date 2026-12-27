//! ufg-cook — the asset cooker binary (SPEC.md 2.4).
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use ufg_cook::cook;

#[derive(Parser)]
#[command(about = "Cook assets into cooked/ (incremental, parallel)", version)]
struct Cli {
    /// What to cook.
    kind: cook::Kind,
    /// Cook a single asset by id instead of all.
    #[arg(long)]
    id: Option<String>,
    /// Cook quality: draft or final.
    #[arg(long, default_value = "final")]
    quality: cook::Quality,
    /// Source data directory.
    #[arg(long, default_value = "data")]
    data: PathBuf,
    /// Output directory.
    #[arg(long, default_value = "cooked")]
    out: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cook::run(
        &cli.kind,
        cli.id.as_deref(),
        &cli.quality,
        &cli.data,
        &cli.out,
    ) {
        Ok(report) => {
            println!(
                "ran {} steps, skipped {} steps",
                report.ran.len(),
                report.skipped.len()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ufg-cook: {error}");
            ExitCode::FAILURE
        }
    }
}
