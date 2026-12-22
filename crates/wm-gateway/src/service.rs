//! The running gateway: MQTT over TLS in, core in the middle, logs and alert topics out.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS, TlsConfiguration, Transport};
use tokio::sync::mpsc;

use crate::config::{ConfigError, SiteConfig};
use crate::core::{Gateway, Output, SecurityKind, Stats};
use crate::store::{self, Store};

/// Topic filter the gateway subscribes to; nodes publish to `wm/frames/<node id>`.
pub const FRAMES_FILTER: &str = "wm/frames/+";
/// Prefix of alert topics: `wm/alerts/<room>`.
pub const ALERTS_PREFIX: &str = "wm/alerts/";

/// Why the gateway stopped or did not start.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// No or invalid site configuration (WM-FUN-10).
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// TLS set-up failed.
    #[error("TLS: {0}")]
    Tls(String),
    /// Logs could not be opened or written.
    #[error("data directory: {0}")]
    Io(#[from] std::io::Error),
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Runs the gateway on `data_dir` until `shutdown` completes, then returns the frame counts.
///
/// # Errors
///
/// [`ServiceError`] when the configuration, TLS or the data directory fail.
pub async fn run(
    data_dir: &Path,
    password: Option<String>,
    shutdown: impl std::future::Future<Output = ()>,
) -> Result<Stats, ServiceError> {
    let cfg = SiteConfig::load(&data_dir.join(store::SITE))?;
    let tls = crate::tls::client_config(&data_dir.join(&cfg.gateway.ca_file)).map_err(ServiceError::Tls)?;

    let mut gw = Gateway::new(&cfg, now_ms());
    let past = store::read_frames(data_dir)?;
    for rec in &past.frames {
        gw.restore(rec, now_ms());
    }
    let mut log = Store::open(data_dir)?;
    let loaded = SecurityKind::ConfigLoaded {
        rooms: cfg.rooms.len(),
        nodes: cfg.nodes.len(),
    };
    for kind in [loaded].into_iter().chain(past.damage()) {
        if let Some(o) = gw.security(kind, None, now_ms()) {
            log.record(&o)?;
        }
    }

    let mut mqtt = MqttOptions::new("wm-gateway", cfg.gateway.broker_host.clone(), cfg.gateway.broker_port);
    mqtt.set_keep_alive(Duration::from_secs(5))
        .set_clean_session(false)
        .set_inflight(1_000)
        .set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(tls)));
    if let Some(pw) = password {
        mqtt.set_credentials(cfg.gateway.username.clone(), pw);
    }
    let (client, mut eventloop) = AsyncClient::new(mqtt, 10_000);

    let (tx, mut rx) = mpsc::channel::<(String, Vec<u8>, u64)>(20_000);
    let sub = client.clone();
    let poller = tokio::spawn(async move {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    if tx.send((p.topic, p.payload.to_vec(), now_ms())).await.is_err() {
                        break;
                    }
                }
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    tracing::info!("connected to broker");
                    let _ = sub.subscribe(FRAMES_FILTER, QoS::AtLeastOnce).await;
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("broker connection: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });

    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tokio::pin!(shutdown);
    let result = loop {
        tokio::select! {
            () = &mut shutdown => break Ok(()),
            Some((topic, payload, at)) = rx.recv() => {
                let outs = gw.ingest_from(&topic, &payload, at);
                if let Err(e) = handle(&client, &mut log, &outs).await { break Err(e) }
            }
            _ = tick.tick() => {
                let outs = gw.tick(now_ms());
                if let Err(e) = handle(&client, &mut log, &outs).await { break Err(e) }
                if let Err(e) = log.flush() { break Err(e) }
            }
        }
    };
    poller.abort();
    log.flush()?;
    result?;
    Ok(gw.stats())
}

async fn handle(client: &AsyncClient, log: &mut Store, outs: &[Output]) -> std::io::Result<()> {
    for o in outs {
        log.record(o)?;
        match o {
            Output::Alert(a) => {
                tracing::info!(room = %a.room, rule = ?a.rule, state = ?a.state, "alert");
                let topic = format!("{ALERTS_PREFIX}{}", a.room);
                if let Err(e) = client.publish(topic, QoS::AtLeastOnce, false, a.to_json()).await {
                    tracing::warn!("alert not published: {e}");
                }
            }
            Output::Security(e) => tracing::warn!(?e, "security event"),
            Output::Accepted(_) => {}
        }
    }
    Ok(())
}

/// Default data directory relative to the working directory.
pub fn default_data_dir() -> PathBuf {
    PathBuf::from("var")
}
