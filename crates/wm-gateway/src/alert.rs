//! Alerts: what the gateway raises for people. Every alert carries the indicative notice (WM-FUN-09).

use serde::Serialize;
use wm_shared::thresholds::INDICATIVE_NOTICE;

/// How serious an alert is (see `GLOSSARY.md`).
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An indicative reading reaches the value of a legal limit, the minimum temperature or the 35 °C cap.
    Alarm,
    /// An action value is reached before the limit: the EU noise action value, or the § 30a heat duty threshold.
    Warning,
    /// A guideline or operator-set value is crossed, a re-measurement looks due, or a node is silent.
    Advisory,
}

/// The rule behind an alert.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// Daily noise exposure at the lower action value.
    NoiseExposureWarning,
    /// Daily noise exposure at the NDN.
    NoiseExposureAlarm,
    /// Daily noise exposure above half the NDN.
    NoiseRemeasure,
    /// Maximum A-weighted level.
    NoiseMaxLevel,
    /// C-weighted peak level.
    NoisePeak,
    /// 5-minute mean temperature below the room's floor.
    LowTemperature,
    /// 5-minute mean temperature above the § 30a duty threshold (28 °C, or 25 °C for heavy physical work).
    HighTemperature,
    /// 5-minute mean temperature above the § 30a cap of 35 °C.
    MaxTemperature,
    /// 5-minute mean CO2 at the ventilation guideline.
    Ventilation,
    /// 8-hour CO2 mean at the NDS.
    Co2Nds,
    /// 15-minute CO2 mean at the NDSCh.
    Co2Ndsch,
    /// 5-minute mean illuminance below the configured value.
    LowIlluminance,
    /// Illuminance ratio between adjacent rooms above 5:1.
    IlluminanceRatio,
    /// A node has sent nothing for 5 seconds.
    NodeOffline,
}

impl Rule {
    /// Alert kind for this rule.
    pub fn kind(self) -> Kind {
        match self {
            Self::NoiseExposureAlarm
            | Self::NoiseMaxLevel
            | Self::NoisePeak
            | Self::LowTemperature
            | Self::MaxTemperature
            | Self::Co2Nds
            | Self::Co2Ndsch => Kind::Alarm,
            Self::NoiseExposureWarning | Self::HighTemperature => Kind::Warning,
            Self::NoiseRemeasure
            | Self::Ventilation
            | Self::LowIlluminance
            | Self::IlluminanceRatio
            | Self::NodeOffline => Kind::Advisory,
        }
    }

    /// Requirement the rule implements.
    pub fn requirement(self) -> &'static str {
        match self {
            Self::NoiseExposureWarning => "WM-ALM-01",
            Self::NoiseExposureAlarm => "WM-ALM-02",
            Self::NoiseMaxLevel => "WM-ALM-03",
            Self::NoisePeak => "WM-ALM-04",
            Self::LowTemperature => "WM-ALM-05",
            Self::HighTemperature => "WM-ALM-12",
            Self::MaxTemperature => "WM-ALM-13",
            Self::Ventilation => "WM-ALM-06",
            Self::Co2Nds => "WM-ALM-07",
            Self::Co2Ndsch => "WM-ALM-08",
            Self::LowIlluminance => "WM-ALM-09",
            Self::IlluminanceRatio => "WM-ALM-10",
            Self::NoiseRemeasure => "WM-ALM-11",
            Self::NodeOffline => "WM-FUN-08",
        }
    }

    /// Unit of the value and threshold.
    pub fn unit(self) -> &'static str {
        match self {
            Self::NoiseExposureWarning | Self::NoiseExposureAlarm | Self::NoiseRemeasure => "Pa2s",
            Self::NoiseMaxLevel => "dB(A)",
            Self::NoisePeak => "dB(C)",
            Self::LowTemperature | Self::HighTemperature | Self::MaxTemperature => "degC",
            Self::Ventilation => "ppm",
            Self::Co2Nds | Self::Co2Ndsch => "mg/m3",
            Self::LowIlluminance => "lx",
            Self::IlluminanceRatio => "ratio",
            Self::NodeOffline => "s",
        }
    }
}

/// Raised or cleared.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// The condition started.
    Raised,
    /// The condition ended.
    Cleared,
}

impl From<bool> for State {
    /// `true` (the condition holds) is [`State::Raised`].
    fn from(holds: bool) -> Self {
        if holds { Self::Raised } else { Self::Cleared }
    }
}

/// One alert change.
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    /// Time of the reading (or gateway time for node-offline) that changed the state, ms since the Unix epoch.
    pub at_ms: u64,
    /// Room ID, or `a|b` for a pair of adjacent rooms.
    pub room: String,
    /// The rule.
    pub rule: Rule,
    /// Raised or cleared.
    pub state: State,
    /// Value that triggered the change.
    pub value: f64,
    /// Threshold of the rule.
    pub threshold: f64,
}

#[derive(Serialize)]
struct Wire<'a> {
    at_ms: u64,
    room: &'a str,
    rule: Rule,
    kind: Kind,
    state: State,
    value: f64,
    threshold: f64,
    unit: &'static str,
    requirement: &'static str,
    notice: &'static str,
}

impl Alert {
    /// JSON for the alert topic and the alert log, with kind, unit, requirement and the indicative notice.
    pub fn to_json(&self) -> String {
        serde_json::to_string(&Wire {
            at_ms: self.at_ms,
            room: &self.room,
            rule: self.rule,
            kind: self.rule.kind(),
            state: self.state,
            value: self.value,
            threshold: self.threshold,
            unit: self.rule.unit(),
            requirement: self.rule.requirement(),
            notice: INDICATIVE_NOTICE,
        })
        .unwrap_or_default()
    }
}
