//! `wm-node-sim`: generate node keys and run simulated nodes against a broker over TLS.
#![expect(clippy::print_stdout, reason = "keygen prints the public key for the registry")]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use wm_node::Node;
use wm_node::sim::{self, Connection, Scenario};

#[derive(Parser)]
#[command(version, about = "Simulated workshop monitor node (step 1)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate a node key, write it to a file (mode 600) and print the public key for site.toml.
    Keygen {
        /// Where to write the private key (hex).
        #[arg(long)]
        out: PathBuf,
    },
    /// Run one simulated node. Broker password from `WM_BROKER_PASSWORD`.
    Run {
        /// Node ID (also the MQTT user name).
        #[arg(long)]
        id: u32,
        /// Private key file from `keygen`.
        #[arg(long)]
        key_file: PathBuf,
        /// Broker as host:port.
        #[arg(long)]
        broker: String,
        /// Site CA certificate (PEM).
        #[arg(long)]
        ca: PathBuf,
        /// Simulated room.
        #[arg(long, value_enum, default_value = "normal")]
        scenario: Scenario,
        /// Stop after this many seconds (default: run until stopped).
        #[arg(long)]
        seconds: Option<u64>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt().with_writer(std::io::stderr).init();
    match Box::pin(run(Cli::parse())).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Keygen { out } => {
            let key = sim::generate_key().map_err(|e| e.to_string())?;
            write_private(&out, &hex::encode(key.to_bytes()))?;
            println!("{}", hex::encode(key.verifying_key().to_bytes()));
            Ok(())
        }
        Command::Run {
            id,
            key_file,
            broker,
            ca,
            scenario,
            seconds,
        } => {
            let (host, port) = broker.rsplit_once(':').ok_or("--broker must be host:port")?;
            let port = port.parse::<u16>().map_err(|e| format!("--broker port: {e}"))?;
            let conn = Connection {
                host: host.to_owned(),
                port,
                tls: client_config(&ca)?,
                password: std::env::var("WM_BROKER_PASSWORD").ok(),
            };
            let node = Node::new(id, sim::read_key(&key_file)?, sim::unix_ms());
            let lost = Box::pin(sim::run(node, scenario, conn, seconds)).await;
            tracing::info!(lost, "stopped");
            Ok(())
        }
    }
}

fn write_private(path: &PathBuf, text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    writeln!(f, "{text}").map_err(|e| e.to_string())
}

fn client_config(ca: &PathBuf) -> Result<std::sync::Arc<rustls::ClientConfig>, String> {
    use rustls_pki_types::CertificateDer;
    use rustls_pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_file_iter(ca).map_err(|e| format!("{}: {e}", ca.display()))? {
        roots.add(cert.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    let cfg =
        rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(std::sync::Arc::new(cfg))
}
