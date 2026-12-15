use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "crash-cli",
    about = "Prepare and inspect the October 10, 2025 Hyperliquid reconstruction"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Inspect,
    Download,
    Normalize,
    Reconstruct,
    Analyze,
    Aggregate,
    Validate,
    Benchmark,
    Prepare,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = crash_storage::data_root();
    let root = root.as_path();
    let mut report = |message: String| println!("{message}");
    match cli.command {
        Command::Inspect => crash_ingestion::inspect(root, &mut report),
        Command::Download => crash_ingestion::download_sources(root, &mut report),
        Command::Normalize => completed(
            crash_normalization::normalize(root),
            "Normalized source fills",
        ),
        Command::Reconstruct => completed(
            crash_reconstruction::reconstruct(root),
            "Reconstructed execution candles",
        ),
        Command::Analyze => completed(crash_analytics::analyze(root), "Computed analytical tables"),
        Command::Aggregate => aggregate(root),
        Command::Validate => crash_analytics::validate(root, &mut report),
        Command::Benchmark => crash_analytics::benchmark(root, &mut report),
        Command::Prepare => {
            crash_ingestion::download_sources(root, &mut report)?;
            crash_ingestion::inspect(root, &mut report)?;
            crash_normalization::normalize(root)?;
            crash_reconstruction::reconstruct(root)?;
            crash_analytics::validate(root, &mut report)?;
            aggregate(root)
        }
    }
}

fn aggregate(root: &std::path::Path) -> Result<()> {
    crash_analytics::analyze(root)?;
    crash_ingestion::mark_sources_processed(root)?;
    completed(crash_storage::export(root), "Exported Parquet aggregates")
}

fn completed(result: Result<()>, message: &str) -> Result<()> {
    result?;
    println!("{message}");
    Ok(())
}
