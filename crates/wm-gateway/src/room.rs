//! Room state: daily noise exposure, rolling means and which alerts are active.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use wm_shared::frame::Reading;
use wm_shared::thresholds as th;

use crate::alert::{Alert, Rule, State};
use crate::config::{Room, WorkType};

const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
/// Minutes of history kept: the 8-hour CO2 mean needs 480.
const HISTORY_MIN: u64 = 480;

#[derive(Clone, Copy, Debug, Default)]
struct Acc {
    sum: f64,
    n: u32,
}

impl Acc {
    fn add(&mut self, x: f64) {
        self.sum += x;
        self.n += 1;
    }
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    minute: u64,
    temperature: Acc,
    co2: Acc,
    lux: Acc,
}

/// Which rolling mean.
#[derive(Clone, Copy, Debug)]
enum Quantity {
    Temperature,
    Co2,
    Lux,
}

#[derive(Debug)]
pub(crate) struct RoomState {
    cfg: Room,
    day: Option<u64>,
    exposure_pa2s: HashMap<u32, f64>,
    loud_max: HashSet<u32>,
    loud_peak: HashSet<u32>,
    minutes: VecDeque<Bucket>,
    active: BTreeSet<Rule>,
}

impl RoomState {
    pub(crate) fn new(cfg: Room) -> Self {
        Self {
            cfg,
            day: None,
            exposure_pa2s: HashMap::new(),
            loud_max: HashSet::new(),
            loud_peak: HashSet::new(),
            minutes: VecDeque::new(),
            active: BTreeSet::new(),
        }
    }

    /// Daily noise exposure of the room: the highest of its nodes (worst position), Pa²·s.
    pub(crate) fn exposure_pa2s(&self) -> f64 {
        self.exposure_pa2s.values().copied().fold(0.0, f64::max)
    }

    /// Mean illuminance over the last 5 minutes, if any reading is in the window.
    pub(crate) fn lux_mean_5min(&self) -> Option<f64> {
        self.mean(Quantity::Lux, 5)
    }

    /// Adds one reading and returns the alerts whose state changed.
    pub(crate) fn update(&mut self, node: u32, r: &Reading, shift_offset_ms: u64) -> Vec<Alert> {
        let mut out = Vec::new();
        let at = r.timestamp_ms;
        let day = r.timestamp_ms.saturating_sub(shift_offset_ms) / DAY_MS;
        match self.day {
            Some(d) if day < d => {} // late reading from an earlier day: kept in the log, not in today's sum
            Some(d) if day == d => self.add_exposure(node, r),
            _ => {
                self.day = Some(day);
                self.exposure_pa2s.clear();
                for rule in [
                    Rule::NoiseExposureWarning,
                    Rule::NoiseRemeasure,
                    Rule::NoiseExposureAlarm,
                ] {
                    self.set(rule, State::Cleared, at, 0.0, threshold_of(rule), &mut out);
                }
                self.add_exposure(node, r);
            }
        }
        self.add_to_minutes(r);

        let exposure = self.exposure_pa2s();
        for rule in [
            Rule::NoiseExposureWarning,
            Rule::NoiseRemeasure,
            Rule::NoiseExposureAlarm,
        ] {
            if exposure >= threshold_of(rule) {
                self.set(rule, State::Raised, at, exposure, threshold_of(rule), &mut out);
            }
        }

        let lamax = centi(r.lafmax_centi_db);
        track(&mut self.loud_max, node, lamax, th::LAMAX_ALARM_DB);
        let on = !self.loud_max.is_empty();
        self.set(Rule::NoiseMaxLevel, on.into(), at, lamax, th::LAMAX_ALARM_DB, &mut out);
        let lcpeak = centi(r.lcpeak_centi_db);
        track(&mut self.loud_peak, node, lcpeak, th::LCPEAK_ALARM_DB);
        let on = !self.loud_peak.is_empty();
        self.set(Rule::NoisePeak, on.into(), at, lcpeak, th::LCPEAK_ALARM_DB, &mut out);

        if self.cfg.min_temperature_exempt.is_none()
            && let Some(t) = self.mean(Quantity::Temperature, 5)
        {
            let floor = match self.cfg.work_type {
                WorkType::LightWorkOrOffice => th::MIN_TEMP_LIGHT_WORK_C,
                WorkType::Other => th::MIN_TEMP_OTHER_WORK_C,
            };
            let active = self.active.contains(&Rule::LowTemperature);
            let on = if active {
                t < floor + th::TEMP_HYSTERESIS_C
            } else {
                t < floor
            };
            self.set(Rule::LowTemperature, on.into(), at, t, floor, &mut out);
        }
        if let Some(t) = self.mean(Quantity::Temperature, 5) {
            let duty = if self.cfg.heavy_physical_work {
                th::HEAT_DUTY_HEAVY_WORK_C
            } else {
                th::HEAT_DUTY_C
            };
            self.set_above(Rule::HighTemperature, t, duty, at, &mut out);
            if self.cfg.max_temperature_exempt.is_none() {
                self.set_above(Rule::MaxTemperature, t, th::MAX_TEMP_C, at, &mut out);
            }
        }

        if let Some(ppm) = self.mean(Quantity::Co2, 5) {
            self.set(
                Rule::Ventilation,
                (ppm >= th::CO2_VENTILATION_PPM).into(),
                at,
                ppm,
                th::CO2_VENTILATION_PPM,
                &mut out,
            );
        }
        let mg = th::co2_ppm_to_mg_m3(self.twa_co2_ppm(15));
        self.set(
            Rule::Co2Ndsch,
            (mg >= th::CO2_NDSCH_MG_M3).into(),
            at,
            mg,
            th::CO2_NDSCH_MG_M3,
            &mut out,
        );
        let mg = th::co2_ppm_to_mg_m3(self.twa_co2_ppm(HISTORY_MIN));
        self.set(
            Rule::Co2Nds,
            (mg >= th::CO2_NDS_MG_M3).into(),
            at,
            mg,
            th::CO2_NDS_MG_M3,
            &mut out,
        );
        if let (Some(min_lux), Some(lux)) = (self.cfg.maintained_illuminance_lux, self.lux_mean_5min()) {
            self.set(Rule::LowIlluminance, (lux < min_lux).into(), at, lux, min_lux, &mut out);
        }
        out
    }

    fn add_exposure(&mut self, node: u32, r: &Reading) {
        let laeq = centi(r.laeq_centi_db);
        // One reading covers one second: E = p0² · 10^(L/10) · 1 s.
        *self.exposure_pa2s.entry(node).or_default() += th::P0_PA * th::P0_PA * 10f64.powf(laeq / 10.0);
    }

    fn add_to_minutes(&mut self, r: &Reading) {
        let minute = r.timestamp_ms / MINUTE_MS;
        let idx = if let Some(i) = self.minutes.iter().position(|b| b.minute == minute) {
            i
        } else {
            if self.minutes.back().is_some_and(|b| b.minute > minute) {
                return; // older than the newest minute and not kept: too late for the rolling means
            }
            self.minutes.push_back(Bucket {
                minute,
                temperature: Acc::default(),
                co2: Acc::default(),
                lux: Acc::default(),
            });
            while self.minutes.front().is_some_and(|b| b.minute + HISTORY_MIN <= minute) {
                self.minutes.pop_front();
            }
            self.minutes.len() - 1
        };
        let b = &mut self.minutes[idx];
        b.temperature.add(f64::from(r.temperature_centi_c) / 100.0);
        b.co2.add(f64::from(r.co2_ppm));
        b.lux.add(f64::from(r.illuminance_lux));
    }

    /// Mean of a quantity over the last `window` minutes, counted back from the newest reading's minute.
    fn mean(&self, q: Quantity, window: u64) -> Option<f64> {
        let newest = self.minutes.back()?.minute;
        let acc = self
            .minutes
            .iter()
            .filter(|b| b.minute + window > newest)
            .map(|b| match q {
                Quantity::Temperature => b.temperature,
                Quantity::Co2 => b.co2,
                Quantity::Lux => b.lux,
            })
            .fold(Acc::default(), |a, b| Acc {
                sum: a.sum + b.sum,
                n: a.n + b.n,
            });
        (acc.n > 0).then(|| acc.sum / f64::from(acc.n))
    }

    /// Time-weighted average CO2 over the last `window` minutes, with minutes without readings counted as zero
    /// (the TWA definition: exposure summed over the reference period, divided by its length).
    fn twa_co2_ppm(&self, window: u64) -> f64 {
        let Some(newest) = self.minutes.back().map(|b| b.minute) else {
            return 0.0;
        };
        let sum: f64 = self
            .minutes
            .iter()
            .filter(|b| b.minute + window > newest && b.co2.n > 0)
            .map(|b| b.co2.sum / f64::from(b.co2.n))
            .sum();
        #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "at most 480 minutes")]
        let minutes = window as f64;
        sum / minutes
    }

    /// Records the rule's new state and emits an alert when it changes.
    fn set(&mut self, rule: Rule, state: State, at_ms: u64, value: f64, threshold: f64, out: &mut Vec<Alert>) {
        let changed = match state {
            State::Raised => self.active.insert(rule),
            State::Cleared => self.active.remove(&rule),
        };
        if changed {
            out.push(Alert {
                at_ms,
                room: self.cfg.id.clone(),
                rule,
                state,
                value,
                threshold,
            });
        }
    }

    /// Raises `rule` when `t` exceeds `limit`; clears it once `t` is back at or below `limit` minus the hysteresis.
    fn set_above(&mut self, rule: Rule, t: f64, limit: f64, at_ms: u64, out: &mut Vec<Alert>) {
        let on = if self.active.contains(&rule) {
            t > limit - th::TEMP_HYSTERESIS_C
        } else {
            t > limit
        };
        self.set(rule, on.into(), at_ms, t, limit, out);
    }
}

/// Keeps `set` as the nodes whose latest level is at or above `limit`.
fn track(set: &mut HashSet<u32>, node: u32, level: f64, limit: f64) {
    if level >= limit {
        set.insert(node);
    } else {
        set.remove(&node);
    }
}

fn centi(x: u16) -> f64 {
    f64::from(x) / 100.0
}

fn threshold_of(rule: Rule) -> f64 {
    match rule {
        Rule::NoiseExposureWarning => th::NOISE_WARNING_PA2S,
        Rule::NoiseRemeasure => th::NOISE_REMEASURE_PA2S,
        _ => th::NOISE_ALARM_PA2S,
    }
}
