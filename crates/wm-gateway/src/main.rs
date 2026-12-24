//! `wm-gateway`: run the gateway, check or erase its data directory, export readings, look for updates.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use wm_gateway::config::SiteConfig;
use wm_gateway::{service, store, update};

#[derive(Parser)]
#[command(
    version,
    about = "Workshop monitor gateway (indicative readings, not accredited measurements)"
)]
struct Cli {
    /// Data directory holding site.toml, the CA file and the logs.
    #[arg(long, default_value = "var", global = true)]
    data_dir: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Connect to the broker and process frames until Ctrl-C. Broker password from `WM_BROKER_PASSWORD`.
    Run,
    /// Validate site.toml and exit.
    CheckConfig,
    /// Write all accepted readings as CSV to stdout.
    Export,
    /// Ask GitHub whether a newer release exists. Installs nothing. Exit code 0: none, 3: update available, 1: no answer.
    CheckUpdate,
    /// Erase all data and settings in the data directory (asks for --yes).
    Erase {
        /// Confirm the erase.
        #[arg(long)]
        yes: bool,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Run => {
            let shutdown = async {
                let _ = tokio::signal::ctrl_c().await;
            };
            service::run(&cli.data_dir, std::env::var("WM_BROKER_PASSWORD").ok(), shutdown)
                .await
                .map(|s| tracing::info!(accepted = s.accepted, rejected = s.rejected, "stopped"))
                .map_err(|e| e.to_string())
        }
        Command::CheckConfig => SiteConfig::load(&cli.data_dir.join(store::SITE))
            .map(|c| tracing::info!(rooms = c.rooms.len(), nodes = c.nodes.len(), "configuration valid"))
            .map_err(|e| e.to_string()),
        Command::Export => store::export_csv(&cli.data_dir, &mut std::io::stdout().lock(), service::now_ms())
            .map_err(|e| e.to_string()),
        Command::CheckUpdate => match check_update() {
            Ok(code) => return code,
            Err(e) => Err(e.to_string()),
        },
        Command::Erase { yes: false } => Err("erase deletes all data, keys and settings; add --yes to confirm".into()),
        Command::Erase { yes: true } => store::erase(&cli.data_dir, service::now_ms())
            .map(|()| tracing::info!("data directory erased"))
            .map_err(|e| e.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Prints the answer of the update check and returns its exit code.
fn check_update() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let installed = env!("CARGO_PKG_VERSION");
    let mut out = std::io::stdout().lock();
    Ok(if let Some(update) = update::check(installed)? {
        writeln!(out, "{update}")?;
        ExitCode::from(3)
    } else {
        writeln!(out, "No release newer than {installed} is published.")?;
        ExitCode::SUCCESS
    })
}
