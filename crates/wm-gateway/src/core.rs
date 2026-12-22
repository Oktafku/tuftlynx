//! The gateway core: frames and time in; accepted readings, alerts and security events out. No clock, network or
//! disk inside, so every rule is tested with plain values.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use wm_shared::VerifyingKey;
use wm_shared::frame::{FrameError, Reading, UnverifiedFrame};
use wm_shared::thresholds::ILLUMINANCE_RATIO_MAX;

use crate::alert::{Alert, Rule, State};
use crate::config::SiteConfig;
use crate::room::RoomState;

/// Frames per second looked at from one node, good or bad, once its burst is used up (WM-SEC-09).
pub const RATE_LIMIT_PER_S: u64 = 10;
/// Frames looked at from one node at once (WM-SEC-09). More than the 60 that one minute of the node's normal rate leaves
/// in the broker queue while the gateway is stopped.
pub const RATE_BURST: u64 = 100;
/// Time one frame uses up of a node's allowance, ms.
const FRAME_COST_MS: u64 = 1000 / RATE_LIMIT_PER_S;
/// Allowance of a node that has been quiet, ms.
const FULL_ALLOWANCE_MS: u64 = RATE_BURST * FRAME_COST_MS;
/// Silence after which a node counts as offline (WM-FUN-08).
pub const OFFLINE_AFTER_MS: u64 = 5_000;
/// How far a reading's time or a frame counter may run ahead of the gateway clock, ms (WM-SEC-13).
pub const MAX_AHEAD_MS: u64 = 10_000;
/// Nodes publish to this prefix plus their node ID; the broker lets each node user write only its own (WM-SEC-15).
pub const FRAME_TOPIC_PREFIX: &str = "wm/frames/";

/// What happened to the input.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// A verified reading, to log and to count.
    Accepted(Accepted),
    /// An alert changed state.
    Alert(Alert),
    /// A security event (only when the security log is on).
    Security(SecurityEvent),
}

/// A verified, accepted reading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Accepted {
    /// Sending node.
    pub node: u32,
    /// Its room.
    pub room: String,
    /// Frame counter.
    pub counter: u64,
    /// The reading.
    pub reading: ReadingRecord,
}

/// A reading in the frame log (same fields as the wire reading).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ReadingRecord {
    /// See [`Reading`].
    pub timestamp_ms: u64,
    /// See [`Reading`].
    pub temperature_centi_c: i16,
    /// See [`Reading`].
    pub humidity_deci_pct: u16,
    /// See [`Reading`].
    pub laeq_centi_db: u16,
    /// See [`Reading`].
    pub lafmax_centi_db: u16,
    /// See [`Reading`].
    pub lcpeak_centi_db: u16,
    /// See [`Reading`].
    pub co2_ppm: u16,
    /// See [`Reading`].
    pub illuminance_lux: u32,
}

impl From<Reading> for ReadingRecord {
    fn from(r: Reading) -> Self {
        Self {
            timestamp_ms: r.timestamp_ms,
            temperature_centi_c: r.temperature_centi_c,
            humidity_deci_pct: r.humidity_deci_pct,
            laeq_centi_db: r.laeq_centi_db,
            lafmax_centi_db: r.lafmax_centi_db,
            lcpeak_centi_db: r.lcpeak_centi_db,
            co2_ppm: r.co2_ppm,
            illuminance_lux: r.illuminance_lux,
        }
    }
}

impl From<ReadingRecord> for Reading {
    fn from(r: ReadingRecord) -> Self {
        Self {
            timestamp_ms: r.timestamp_ms,
            temperature_centi_c: r.temperature_centi_c,
            humidity_deci_pct: r.humidity_deci_pct,
            laeq_centi_db: r.laeq_centi_db,
            lafmax_centi_db: r.lafmax_centi_db,
            lcpeak_centi_db: r.lcpeak_centi_db,
            co2_ppm: r.co2_ppm,
            illuminance_lux: r.illuminance_lux,
        }
    }
}

/// A security-relevant event (WM-SEC-08).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SecurityEvent {
    /// Gateway time, ms since the Unix epoch.
    pub at_ms: u64,
    /// Node the event concerns, when known.
    pub node: Option<u32>,
    /// What happened.
    pub kind: SecurityKind,
}

/// Kinds of security events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum SecurityKind {
    /// Bytes that are not a frame.
    Malformed {
        /// Decoder's reason.
        reason: String,
    },
    /// Frame from a node ID not in the registry.
    UnknownNode,
    /// Signature does not verify with the node's key.
    BadSignature,
    /// Counter not higher than the last accepted one.
    Replay {
        /// Last accepted counter.
        last: u64,
        /// Counter in the frame.
        got: u64,
    },
    /// The node used up its burst of [`RATE_BURST`] frames and sends more than [`RATE_LIMIT_PER_S`]; frame dropped.
    RateLimited,
    /// Reading time or counter more than [`MAX_AHEAD_MS`] ahead of the gateway clock.
    AheadOfClock {
        /// Reading time in the frame, ms since the Unix epoch.
        timestamp_ms: u64,
        /// Counter in the frame.
        counter: u64,
    },
    /// The frame's node ID differs from the node ID in its topic; the event's node is the topic's.
    TopicMismatch {
        /// Node ID in the frame.
        claimed: u32,
    },
    /// The site configuration was loaded.
    ConfigLoaded {
        /// Rooms in it.
        rooms: usize,
        /// Nodes in the registry.
        nodes: usize,
    },
    /// All data and settings were erased.
    DataErased,
    /// The accepted readings were exported.
    DataExported {
        /// Readings in the export.
        readings: usize,
    },
    /// The frame log holds lines that can't be read; their readings are missing from the state and from exports.
    LogDamaged {
        /// Unreadable lines.
        lines: usize,
    },
}

impl SecurityKind {
    /// Kind without its values: the key for one event per kind and second (WM-SEC-14).
    fn label(&self) -> &'static str {
        match self {
            Self::Malformed { .. } => "malformed",
            Self::UnknownNode => "unknown_node",
            Self::BadSignature => "bad_signature",
            Self::Replay { .. } => "replay",
            Self::RateLimited => "rate_limited",
            Self::AheadOfClock { .. } => "ahead_of_clock",
            Self::TopicMismatch { .. } => "topic_mismatch",
            Self::ConfigLoaded { .. } => "config_loaded",
            Self::DataErased => "data_erased",
            Self::DataExported { .. } => "data_exported",
            Self::LogDamaged { .. } => "log_damaged",
        }
    }
}

#[derive(Debug)]
struct NodeRuntime {
    room: String,
    key: VerifyingKey,
    last_counter: Option<u64>,
    allowance_ms: u64,
    allowance_at_ms: u64,
    last_seen_ms: u64,
    offline: bool,
}

impl NodeRuntime {
    /// Counts one frame and tells whether the node is within [`RATE_BURST`] and [`RATE_LIMIT_PER_S`]. The allowance
    /// grows with the gateway clock; a clock set back adds nothing but does not stop later growth.
    fn within_rate(&mut self, now_ms: u64) -> bool {
        let grown = now_ms.saturating_sub(self.allowance_at_ms);
        self.allowance_ms = self.allowance_ms.saturating_add(grown).min(FULL_ALLOWANCE_MS);
        self.allowance_at_ms = now_ms;
        let within = self.allowance_ms >= FRAME_COST_MS;
        if within {
            self.allowance_ms -= FRAME_COST_MS;
        }
        within
    }
}

/// Counters for monitoring and the load tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames accepted.
    pub accepted: u64,
    /// Frames rejected for any reason, duplicates included.
    pub rejected: u64,
    /// Security events left out because one of the same kind and node was recorded in that second (WM-SEC-14).
    pub events_suppressed: u64,
}

/// The gateway core.
#[derive(Debug)]
pub struct Gateway {
    security_log: bool,
    shift_offset_ms: u64,
    nodes: HashMap<u32, NodeRuntime>,
    rooms: BTreeMap<String, RoomState>,
    adjacent: Vec<(String, String)>,
    ratio_active: BTreeSet<(String, String)>,
    stats: Stats,
    event_second: u64,
    event_keys: BTreeSet<(&'static str, Option<u32>)>,
}

impl Gateway {
    /// A gateway for a validated site, started at `now_ms`. Nodes count as silent from the start.
    pub fn new(cfg: &SiteConfig, now_ms: u64) -> Self {
        let nodes = cfg
            .nodes
            .iter()
            .map(|n| {
                (
                    n.id,
                    NodeRuntime {
                        room: n.room.clone(),
                        key: n.public_key,
                        last_counter: None,
                        allowance_ms: FULL_ALLOWANCE_MS,
                        allowance_at_ms: now_ms,
                        last_seen_ms: now_ms,
                        offline: false,
                    },
                )
            })
            .collect();
        let mut adjacent: Vec<(String, String)> = cfg
            .rooms
            .iter()
            .flat_map(|r| r.adjacent.iter().map(|a| ordered(&r.id, a)))
            .collect();
        adjacent.sort();
        adjacent.dedup();
        Self {
            security_log: cfg.gateway.security_log,
            shift_offset_ms: u64::from(cfg.gateway.shift_start_utc_hour) * 3_600_000,
            nodes,
            rooms: cfg
                .rooms
                .iter()
                .map(|r| (r.id.clone(), RoomState::new(r.clone())))
                .collect(),
            adjacent,
            ratio_active: BTreeSet::new(),
            stats: Stats::default(),
            event_second: 0,
            event_keys: BTreeSet::new(),
        }
    }

    /// Frame counts so far.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// A security event as output, or nothing when the security log is off.
    pub fn security(&self, kind: SecurityKind, node: Option<u32>, now_ms: u64) -> Option<Output> {
        self.security_log.then_some(Output::Security(SecurityEvent {
            at_ms: now_ms,
            node,
            kind,
        }))
    }

    /// Handles one frame received at `now_ms`, without the checks that need its topic: rate limit and sender.
    pub fn ingest(&mut self, bytes: &[u8], now_ms: u64) -> Vec<Output> {
        let mut out = Vec::new();
        match self.check(bytes, now_ms) {
            Ok((node, room, counter, reading)) => {
                self.stats.accepted += 1;
                out.push(Output::Accepted(Accepted {
                    node,
                    room: room.clone(),
                    counter,
                    reading: reading.into(),
                }));
                if let Some(rt) = self.nodes.get_mut(&node) {
                    rt.last_seen_ms = now_ms;
                    if rt.offline {
                        rt.offline = false;
                        out.push(Output::Alert(offline_alert(&room, State::Cleared, now_ms, 0.0)));
                    }
                }
                out.extend(self.apply(node, &room, &reading).into_iter().map(Output::Alert));
            }
            Err(Some((kind, node))) => {
                self.stats.rejected += 1;
                out.extend(self.rejection(kind, node, now_ms));
            }
            Err(None) => self.stats.rejected += 1, // duplicate delivery of the last frame: dropped quietly
        }
        out
    }

    /// Handles one frame received on `topic` at `now_ms`. The broker lets a node user write only to its own frame
    /// topic, so a frame whose node ID differs from the topic's is refused and recorded under the topic's node
    /// (WM-SEC-15).
    ///
    /// The rate limit comes first (WM-SEC-09): checking signatures on a flood would be slower than the flood, and the
    /// broker queue that all nodes share would overflow.
    pub fn ingest_from(&mut self, topic: &str, bytes: &[u8], now_ms: u64) -> Vec<Output> {
        let sender = topic
            .strip_prefix(FRAME_TOPIC_PREFIX)
            .and_then(|id| id.parse::<u32>().ok());
        if let Some(rt) = sender.and_then(|id| self.nodes.get_mut(&id))
            && !rt.within_rate(now_ms)
        {
            self.stats.rejected += 1;
            return self
                .rejection(SecurityKind::RateLimited, sender, now_ms)
                .into_iter()
                .collect();
        }
        if let Ok(unverified) = UnverifiedFrame::decode(bytes) {
            let claimed = unverified.node_id();
            if sender != Some(claimed) {
                self.stats.rejected += 1;
                return self
                    .rejection(SecurityKind::TopicMismatch { claimed }, sender, now_ms)
                    .into_iter()
                    .collect();
            }
        }
        self.ingest(bytes, now_ms)
    }

    /// The security event for a refused frame, at most one per kind and node in each second (WM-SEC-14). Node IDs
    /// outside the registry share one key, so made-up IDs cannot multiply the events.
    fn rejection(&mut self, kind: SecurityKind, node: Option<u32>, now_ms: u64) -> Option<Output> {
        let second = now_ms / 1000;
        if self.event_second != second {
            self.event_second = second;
            self.event_keys.clear();
        }
        let key_node = node.filter(|id| self.nodes.contains_key(id));
        if !self.event_keys.insert((kind.label(), key_node)) {
            self.stats.events_suppressed += 1;
            return None;
        }
        self.security(kind, node, now_ms)
    }

    /// Time-driven checks: node-offline alerts.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Output> {
        let mut out = Vec::new();
        for rt in self.nodes.values_mut() {
            let silent = now_ms.saturating_sub(rt.last_seen_ms);
            if !rt.offline && silent > OFFLINE_AFTER_MS {
                rt.offline = true;
                #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "seconds of silence")]
                let secs = silent as f64 / 1000.0;
                out.push(Output::Alert(offline_alert(&rt.room, State::Raised, now_ms, secs)));
            }
        }
        out
    }

    /// Replays a reading from the frame log after a restart at `now_ms`: rebuilds room state and the node's counter
    /// without emitting alerts. Records from ahead of the clock are skipped (WM-SEC-13).
    pub fn restore(&mut self, rec: &Accepted, now_ms: u64) {
        let horizon = now_ms.saturating_add(MAX_AHEAD_MS);
        if rec.reading.timestamp_ms > horizon || rec.counter > horizon {
            return;
        }
        if let Some(rt) = self.nodes.get_mut(&rec.node) {
            rt.last_counter = Some(rt.last_counter.map_or(rec.counter, |c| c.max(rec.counter)));
            let room = rt.room.clone();
            self.apply(rec.node, &room, &rec.reading.into());
        }
    }

    /// Daily noise exposure of a room so far, Pa²·s.
    pub fn daily_exposure_pa2s(&self, room: &str) -> Option<f64> {
        self.rooms.get(room).map(RoomState::exposure_pa2s)
    }

    /// Daily noise exposure level of a room so far, `L_EX,8h` in dB: 10·log10(E / (p0² · 8 h)).
    pub fn lex_8h_db(&self, room: &str) -> Option<f64> {
        use wm_shared::thresholds::{EIGHT_HOURS_S, P0_PA};
        self.daily_exposure_pa2s(room)
            .filter(|e| *e > 0.0)
            .map(|e| 10.0 * (e / (P0_PA * P0_PA * EIGHT_HOURS_S)).log10())
    }

    #[expect(clippy::type_complexity, reason = "private: accepted tuple or rejection reason")]
    fn check(
        &mut self,
        bytes: &[u8],
        now_ms: u64,
    ) -> Result<(u32, String, u64, Reading), Option<(SecurityKind, Option<u32>)>> {
        let unverified = UnverifiedFrame::decode(bytes).map_err(|e| {
            Some((
                SecurityKind::Malformed {
                    reason: format!("{e:?}"),
                },
                None,
            ))
        })?;
        let id = unverified.node_id();
        let Some(rt) = self.nodes.get_mut(&id) else {
            return Err(Some((SecurityKind::UnknownNode, Some(id))));
        };
        let frame = unverified.verify(&rt.key).map_err(|e| match e {
            FrameError::BadSignature => Some((SecurityKind::BadSignature, Some(id))),
            other => Some((
                SecurityKind::Malformed {
                    reason: format!("{other:?}"),
                },
                Some(id),
            )),
        })?;
        let horizon = now_ms.saturating_add(MAX_AHEAD_MS);
        if frame.reading.timestamp_ms > horizon || frame.counter > horizon {
            return Err(Some((
                SecurityKind::AheadOfClock {
                    timestamp_ms: frame.reading.timestamp_ms,
                    counter: frame.counter,
                },
                Some(id),
            )));
        }
        if let Some(last) = rt.last_counter {
            if frame.counter == last {
                return Err(None);
            }
            if frame.counter < last {
                return Err(Some((
                    SecurityKind::Replay {
                        last,
                        got: frame.counter,
                    },
                    Some(id),
                )));
            }
        }
        rt.last_counter = Some(frame.counter);
        Ok((id, rt.room.clone(), frame.counter, frame.reading))
    }

    fn apply(&mut self, node: u32, room: &str, reading: &Reading) -> Vec<Alert> {
        let Some(state) = self.rooms.get_mut(room) else {
            return Vec::new();
        };
        let mut alerts = state.update(node, reading, self.shift_offset_ms);
        let pairs: Vec<(String, String)> = self
            .adjacent
            .iter()
            .filter(|(a, b)| a == room || b == room)
            .cloned()
            .collect();
        for (a, b) in pairs {
            let means = self
                .rooms
                .get(&a)
                .and_then(RoomState::lux_mean_5min)
                .zip(self.rooms.get(&b).and_then(RoomState::lux_mean_5min));
            let Some((la, lb)) = means else { continue };
            let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
            let ratio = if lo > 0.0 { hi / lo } else { f64::INFINITY };
            let key = (a.clone(), b.clone());
            let on = ratio > ILLUMINANCE_RATIO_MAX;
            let changed = if on {
                self.ratio_active.insert(key)
            } else {
                self.ratio_active.remove(&key)
            };
            if changed {
                alerts.push(Alert {
                    at_ms: reading.timestamp_ms,
                    room: format!("{a}|{b}"),
                    rule: Rule::IlluminanceRatio,
                    state: if on { State::Raised } else { State::Cleared },
                    value: if ratio.is_finite() { ratio } else { f64::MAX },
                    threshold: ILLUMINANCE_RATIO_MAX,
                });
            }
        }
        alerts
    }
}

fn ordered(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_owned(), b.to_owned())
    } else {
        (b.to_owned(), a.to_owned())
    }
}

fn offline_alert(room: &str, state: State, at_ms: u64, secs: f64) -> Alert {
    #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "5 000 ms as seconds")]
    let threshold = OFFLINE_AFTER_MS as f64 / 1000.0;
    Alert {
        at_ms,
        room: room.to_owned(),
        rule: Rule::NodeOffline,
        state,
        value: secs,
        threshold,
    }
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
