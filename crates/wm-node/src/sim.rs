//! PC simulator around the node core: key generation, simulated sensors and the MQTT over TLS client.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS, TlsConfiguration, Transport};
use wm_shared::SigningKey;

use crate::{EnvSample, Link, Node};

/// Generates a node key from the operating system's random source (WM-SEC-01: one key per node, no defaults).
///
/// # Errors
///
/// When the operating system has no random source.
pub fn generate_key() -> Result<SigningKey, getrandom::Error> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed)?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Reads a node key: 64 hex digits.
///
/// # Errors
///
/// When the file can't be read or isn't a key.
pub fn read_key(path: &Path) -> Result<SigningKey, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut seed = [0u8; 32];
    hex::decode_to_slice(text.trim(), &mut seed).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// What the simulated room is like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Scenario {
    /// Normal workshop: about 75 dB(A), 20 °C, fresh air, good light.
    Normal,
    /// Loud machinery: about 92 dB(A), and every 10 s an impact of about 120 dB(A) `L_AFmax`.
    Loud,
    /// Unheated room: 12 °C.
    Cold,
    /// Poor ventilation: CO2 climbing past 1000 ppm.
    Stuffy,
}

/// Simple deterministic noise source (xorshift), enough for a test signal.
#[derive(Debug)]
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "test signal")]
        let x = self.0 as f32 / u32::MAX as f32;
        2.0 * x - 1.0
    }
}

/// One simulated second of microphone samples (Pa, 48 kHz) and sensor values for a scenario.
fn simulate_second(scenario: Scenario, second: u64, noise: &mut Noise) -> (Vec<f32>, EnvSample) {
    let (level_db, impact) = match scenario {
        Scenario::Loud => (92.0, second.is_multiple_of(10)),
        _ => (75.0, false),
    };
    // Uniform noise has RMS amplitude / sqrt(3).
    let amp = 20e-6 * 10f32.powf(level_db / 20.0) * 3f32.sqrt();
    let mut audio: Vec<f32> = (0..48_000).map(|_| amp * noise.next()).collect();
    if impact {
        // 300 ms of a 1 kHz tone at 120 dB: time weighting F (125 ms) reaches about 119.6 dB(A) L_AFmax.
        let peak = 20e-6 * 10f32.powf(120.0 / 20.0) * 2f32.sqrt();
        for (i, s) in audio.iter_mut().take(14_400).enumerate() {
            #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "test signal")]
            let t = i as f32 / 48_000.0;
            *s += peak * (2.0 * core::f32::consts::PI * 1_000.0 * t).sin();
        }
    }
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "seconds of simulation"
    )]
    let s = second as f32;
    let env = EnvSample {
        temperature_c: if scenario == Scenario::Cold { 12.0 } else { 20.0 } + 0.2 * noise.next(),
        humidity_pct: 45.0 + noise.next(),
        co2_ppm: if scenario == Scenario::Stuffy {
            800.0 + s * 2.0
        } else {
            600.0
        } + 5.0 * noise.next(),
        illuminance_lux: 500.0 + 10.0 * noise.next(),
    };
    (audio, env)
}

/// Connection settings of a simulated node.
#[derive(Debug, Clone)]
pub struct Connection {
    /// Broker host (must match its certificate).
    pub host: String,
    /// Broker TLS port.
    pub port: u16,
    /// TLS client configuration (TLS 1.3, site CA).
    pub tls: Arc<rumqttc::tokio_rustls::rustls::ClientConfig>,
    /// MQTT password for the node's user (the node ID).
    pub password: Option<String>,
}

/// Runs a simulated node for `seconds` (or forever with `None`). Returns readings lost to buffer overflow.
pub async fn run(node: Node, scenario: Scenario, conn: Connection, seconds: Option<u64>) -> u32 {
    let mut node = node;
    let id = node.id().to_string();
    let mut opts = MqttOptions::new(format!("wm-node-{id}"), conn.host, conn.port);
    opts.set_keep_alive(Duration::from_secs(5))
        .set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(conn.tls)));
    if let Some(pw) = conn.password {
        opts.set_credentials(id.clone(), pw);
    }
    let (client, mut eventloop) = AsyncClient::new(opts, 100);
    let up = Arc::new(AtomicBool::new(false));
    let up_poll = Arc::clone(&up);
    let poller = tokio::spawn(async move {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => up_poll.store(true, Ordering::Relaxed),
                Ok(_) => {}
                Err(e) => {
                    up_poll.store(false, Ordering::Relaxed);
                    tracing::warn!("node link down: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });
    let topic = format!("wm/frames/{id}");
    let mut noise = Noise(0x9E37_79B9 ^ node.id());
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut second = 0u64;
    while seconds.is_none_or(|n| second < n) {
        tick.tick().await;
        let (audio, env) = simulate_second(scenario, second, &mut noise);
        node.push_audio(&audio);
        node.end_second(unix_ms(), &env);
        let link = if up.load(Ordering::Relaxed) {
            Link::Up
        } else {
            Link::Down
        };
        for f in node.frames(link) {
            if let Err(e) = client
                .publish(topic.clone(), QoS::AtLeastOnce, false, f.as_bytes().to_vec())
                .await
            {
                tracing::warn!("publish: {e}");
            }
        }
        second += 1;
    }
    // Let the last publishes leave before the connection closes.
    tokio::time::sleep(Duration::from_millis(500)).await;
    poller.abort();
    node.lost_readings()
}

/// Milliseconds since the Unix epoch.
pub fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    mod wm_sec_01 {
        use super::super::generate_key;

        #[test]
        fn every_generated_node_key_is_different() {
            let keys: std::collections::HashSet<[u8; 32]> = (0..50)
                .map(|_| generate_key().unwrap().verifying_key().to_bytes())
                .collect();
            assert_eq!(keys.len(), 50, "keys repeat");
        }
    }

    #[test]
    fn loud_scenario_reaches_the_simulated_level() {
        let mut node = crate::Node::new(1, wm_shared::SigningKey::from_bytes(&[1; 32]), 1);
        let mut noise = super::Noise(1);
        for s in 1..=2 {
            let (audio, env) = super::simulate_second(super::Scenario::Loud, s, &mut noise);
            node.push_audio(&audio);
            node.end_second(s * 1000, &env);
        }
        let frames = node.frames(crate::Link::Up);
        let r = wm_shared::frame::UnverifiedFrame::decode(frames[1].as_bytes())
            .unwrap()
            .verify(&wm_shared::SigningKey::from_bytes(&[1; 32]).verifying_key())
            .unwrap()
            .reading;
        // Broadband noise loses some energy in A-weighting; the level lands a few dB below 92.
        assert!((8_500..=9_300).contains(&r.laeq_centi_db), "L_Aeq {}", r.laeq_centi_db);
    }

    #[test]
    fn loud_scenario_impact_crosses_the_maximum_level_limit() {
        // Seconds 0, 10, 20 ... carry an impact meant to trip the 115 dB L_AFmax alarm (WM-ALM-03) in demos.
        let key = wm_shared::SigningKey::from_bytes(&[1; 32]);
        let mut node = crate::Node::new(1, key.clone(), 1);
        let mut noise = super::Noise(1);
        for s in 0..2 {
            let (audio, env) = super::simulate_second(super::Scenario::Loud, s, &mut noise);
            node.push_audio(&audio);
            node.end_second(s * 1000 + 1000, &env);
        }
        let frames = node.frames(crate::Link::Up);
        let level = |i: usize| {
            wm_shared::frame::UnverifiedFrame::decode(frames[i].as_bytes())
                .unwrap()
                .verify(&key.verifying_key())
                .unwrap()
                .reading
                .lafmax_centi_db
        };
        assert!(level(0) >= 11_600, "impact second L_AFmax {}", level(0));
        assert!(level(1) < 11_500, "quiet second L_AFmax {}", level(1));
    }
}
