//! Site configuration: rooms, nodes and broker settings, loaded from `site.toml` in the data directory.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;
use wm_shared::VerifyingKey;

/// What a room is used for. Sets its minimum temperature (Dz.U. 1997 nr 129 poz. 844 § 30).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkType {
    /// Light physical work and offices: 18 °C.
    LightWorkOrOffice,
    /// Other work rooms: 14 °C.
    Other,
}

/// A monitored room.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Room {
    /// Room ID, used in alert topics.
    pub id: String,
    /// Work type (required).
    pub work_type: WorkType,
    /// Set when technology prevents the minimum temperature; the reason is kept with the configuration and the
    /// low-temperature alarm is off for this room.
    pub min_temperature_exempt: Option<String>,
    /// Heavy physical work (more than 1500 kcal per shift for men, 1000 kcal for women): the heat warning starts at
    /// 25 °C instead of 28 °C (§ 30a ust. 3).
    #[serde(default)]
    pub heavy_physical_work: bool,
    /// Set when technology rules out the 35 °C cap (§ 30a ust. 1); the reason is kept with the configuration and the
    /// high-temperature alarm is off for this room. The heat warning stays on.
    pub max_temperature_exempt: Option<String>,
    /// Maintained illuminance for the room's tasks, lux, as the operator takes it from PN-EN 12464-1.
    pub maintained_illuminance_lux: Option<f64>,
    /// IDs of adjacent rooms, for the 5:1 illuminance ratio check.
    #[serde(default)]
    pub adjacent: Vec<String>,
}

/// A node in the device registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeEntry {
    /// Node ID as in its frames.
    pub id: u32,
    /// Room the node is in.
    pub room: String,
    /// The node's Ed25519 public key.
    pub public_key: VerifyingKey,
}

/// Broker connection and gateway options.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GatewaySettings {
    /// Broker host name; must match its TLS certificate.
    pub broker_host: String,
    /// Broker TLS port.
    #[serde(default = "default_port")]
    pub broker_port: u16,
    /// CA certificate (PEM) that signed the broker certificate, relative to the data directory.
    pub ca_file: String,
    /// MQTT user name of the gateway. The password comes from `WM_BROKER_PASSWORD`, never from this file.
    pub username: String,
    /// Security event recording, on by default (WM-SEC-08).
    #[serde(default = "default_true")]
    pub security_log: bool,
    /// UTC hour when the daily noise exposure restarts (shift start).
    #[serde(default = "default_shift_hour")]
    pub shift_start_utc_hour: u8,
}

fn default_port() -> u16 {
    8883
}
fn default_true() -> bool {
    true
}
fn default_shift_hour() -> u8 {
    6
}

/// A validated site configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteConfig {
    /// Gateway options.
    pub gateway: GatewaySettings,
    /// Rooms by ID.
    pub rooms: Vec<Room>,
    /// Device registry.
    pub nodes: Vec<NodeEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNode {
    id: u32,
    room: String,
    public_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    gateway: GatewaySettings,
    #[serde(default, rename = "room")]
    rooms: Vec<Room>,
    #[serde(default, rename = "node")]
    nodes: Vec<RawNode>,
}

/// Why a configuration was refused. Every problem is listed.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// File path.
        path: String,
        /// Cause.
        source: std::io::Error,
    },
    /// Not valid TOML or a required field is missing.
    #[error("invalid site configuration: {0}")]
    Parse(String),
    /// The configuration parses but is inconsistent.
    #[error("invalid site configuration:\n  {}", .0.join("\n  "))]
    Invalid(Vec<String>),
}

impl SiteConfig {
    /// Reads and validates a site configuration file.
    ///
    /// # Errors
    ///
    /// [`ConfigError`] when the file can't be read, doesn't parse or is inconsistent.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.display().to_string(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Parses and validates a site configuration.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Parse`] or [`ConfigError::Invalid`].
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let raw: RawConfig = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        let mut problems = Vec::new();
        let mut room_ids = HashSet::new();
        for r in &raw.rooms {
            if !is_topic_level(&r.id) {
                problems.push(format!("room id {:?} must be 1 to 32 of a-z, 0-9, _ and -", r.id));
            }
            if !room_ids.insert(r.id.as_str()) {
                problems.push(format!("room {:?} is listed twice", r.id));
            }
        }
        for r in &raw.rooms {
            for a in &r.adjacent {
                if !room_ids.contains(a.as_str()) {
                    problems.push(format!("room {:?} is adjacent to unknown room {a:?}", r.id));
                }
            }
            if r.maintained_illuminance_lux
                .is_some_and(|lux| !(lux.is_finite() && lux > 0.0))
            {
                problems.push(format!(
                    "room {:?}: maintained_illuminance_lux must be a positive number",
                    r.id
                ));
            }
        }
        if raw.gateway.shift_start_utc_hour > 23 {
            problems.push("gateway.shift_start_utc_hour must be 0 to 23".into());
        }
        let mut nodes = Vec::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for n in raw.nodes {
            if !seen.insert(n.id) {
                problems.push(format!("node {} is listed twice", n.id));
            }
            if !room_ids.contains(n.room.as_str()) {
                problems.push(format!("node {} is assigned to unknown room {:?}", n.id, n.room));
            }
            match parse_key(&n.public_key) {
                Some(public_key) => nodes.push(NodeEntry {
                    id: n.id,
                    room: n.room,
                    public_key,
                }),
                None => problems.push(format!(
                    "node {}: public_key must be 64 hex digits of an Ed25519 key",
                    n.id
                )),
            }
        }
        if problems.is_empty() {
            Ok(Self {
                gateway: raw.gateway,
                rooms: raw.rooms,
                nodes,
            })
        } else {
            Err(ConfigError::Invalid(problems))
        }
    }
}

/// Room IDs become the topic level in `wm/alerts/<room>`, so they stay plain.
fn is_topic_level(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn parse_key(hex_key: &str) -> Option<VerifyingKey> {
    let mut bytes = [0u8; 32];
    hex::decode_to_slice(hex_key, &mut bytes).ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{ConfigError, SiteConfig, WorkType};

    /// Hex public key of the test node with key seed `seed`.
    pub(crate) fn key_hex(seed: u8) -> String {
        hex::encode(
            wm_shared::SigningKey::from_bytes(&[seed; 32])
                .verifying_key()
                .to_bytes(),
        )
    }

    pub(crate) fn site(extra: &str) -> String {
        format!(
            "[gateway]\nbroker_host = \"localhost\"\nca_file = \"ca.pem\"\nusername = \"gateway\"\n\n\
             [[room]]\nid = \"hall\"\nwork_type = \"other\"\nadjacent = [\"office\"]\n\n\
             [[room]]\nid = \"office\"\nwork_type = \"light_work_or_office\"\nmaintained_illuminance_lux = 500\n\n\
             [[node]]\nid = 1\nroom = \"hall\"\npublic_key = \"{}\"\n{extra}",
            key_hex(1)
        )
    }

    #[test]
    fn valid_site_loads_with_defaults() {
        let cfg = SiteConfig::parse(&site("")).unwrap();
        assert_eq!(cfg.rooms[1].work_type, WorkType::LightWorkOrOffice);
        assert!(!cfg.rooms[0].heavy_physical_work, "heavy physical work off by default");
        assert_eq!(cfg.gateway.broker_port, 8883);
        assert!(cfg.gateway.security_log, "security log on by default");
        assert_eq!(cfg.nodes[0].room, "hall");
    }

    mod wm_fun_10 {
        use super::{ConfigError, SiteConfig, key_hex, site};

        fn problems(text: &str) -> String {
            match SiteConfig::parse(text) {
                Err(ConfigError::Invalid(p)) => p.join("; "),
                Err(ConfigError::Parse(e)) => e,
                other => panic!("expected a refusal, got {other:?}"),
            }
        }

        #[test]
        fn room_without_work_type_is_refused() {
            let text = site("").replace("work_type = \"other\"\n", "");
            assert!(problems(&text).contains("work_type"), "{}", problems(&text));
        }

        #[test]
        fn node_in_unknown_room_is_refused() {
            let text = site(&format!(
                "\n[[node]]\nid = 2\nroom = \"attic\"\npublic_key = \"{}\"\n",
                key_hex(2)
            ));
            assert!(problems(&text).contains("node 2 is assigned to unknown room \"attic\""));
        }

        #[test]
        fn adjacency_to_unknown_room_is_refused() {
            let text = site("").replace("adjacent = [\"office\"]", "adjacent = [\"yard\"]");
            assert!(problems(&text).contains("adjacent to unknown room \"yard\""));
        }

        #[test]
        fn room_id_that_is_not_a_topic_level_is_refused() {
            // The room ID becomes the MQTT topic level `wm/alerts/<room>`; `/`, `+`, `#` would break it.
            for bad in ["hall/2", "hall+", "#", "", "Hall"] {
                let text = site("")
                    .replace("id = \"hall\"", &format!("id = {bad:?}"))
                    .replace("room = \"hall\"", &format!("room = {bad:?}"));
                assert!(problems(&text).contains("room id"), "{bad:?}: {}", problems(&text));
            }
        }

        #[test]
        fn bad_key_and_duplicate_node_are_both_listed() {
            let text = site("\n[[node]]\nid = 1\nroom = \"hall\"\npublic_key = \"zz\"\n");
            let p = problems(&text);
            assert!(p.contains("node 1 is listed twice") && p.contains("public_key"), "{p}");
        }
    }
}
