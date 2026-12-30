//! The node core: one reading per second, a 600-reading buffer for outages, signed frames.

use heapless::{Deque, Vec};
use wm_shared::SigningKey;
use wm_shared::frame::{Frame, FrameBytes, Reading};

use crate::dsp::{LevelMeter, Levels};

/// Readings kept while the gateway is unreachable: 10 minutes at one per second (WM-FUN-07).
pub const BUFFER_READINGS: usize = 600;
/// Frames sent per second at most: the live reading plus a backlog share, below the gateway's per-node limit of 10
/// (WM-SEC-09), so a 10-minute backlog drains in about 2.5 minutes.
pub const MAX_FRAMES_PER_SECOND: usize = 5;

/// State of the link to the broker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Connected: frames can go out.
    Up,
    /// Not connected: readings stay buffered.
    Down,
}

/// Slow-changing sensor values for one second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvSample {
    /// Air temperature, °C.
    pub temperature_c: f32,
    /// Relative humidity, %.
    pub humidity_pct: f32,
    /// CO2 concentration, ppm.
    pub co2_ppm: f32,
    /// Illuminance, lux.
    pub illuminance_lux: f32,
}

/// A sensor node. Owns its signing key; there is no default key and no way to build a node without one
/// (WM-SEC-01).
#[derive(Debug)]
pub struct Node {
    id: u32,
    key: SigningKey,
    counter: u64,
    meter: LevelMeter,
    buffer: Deque<Reading, BUFFER_READINGS>,
    lost: u32,
}

impl Node {
    /// A node with its own key. `next_counter` must be higher than any counter this node has used before; on real
    /// hardware it comes from flash, in the simulator from the clock.
    pub fn new(id: u32, key: SigningKey, next_counter: u64) -> Self {
        Self {
            id,
            key,
            counter: next_counter,
            meter: LevelMeter::new(),
            buffer: Deque::new(),
            lost: 0,
        }
    }

    /// Node ID.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Feeds microphone samples (sound pressure in Pa, 48 kHz). Only levels are kept (WM-SEC-06).
    pub fn push_audio(&mut self, samples_pa: &[f32]) {
        self.meter.push(samples_pa);
    }

    /// Closes the current second: turns the levels and `env` into a reading and buffers it. When the buffer is
    /// full the oldest reading is dropped and counted.
    pub fn end_second(&mut self, timestamp_ms: u64, env: &EnvSample) {
        let reading = to_reading(timestamp_ms, &self.meter.finish_second(), env);
        if self.buffer.is_full() {
            self.buffer.pop_front();
            self.lost = self.lost.saturating_add(1);
        }
        // Cannot fail: a slot was freed above if the buffer was full.
        let _ = self.buffer.push_back(reading);
    }

    /// Signed frames to send now, oldest reading first, at most [`MAX_FRAMES_PER_SECOND`]. Nothing while the link
    /// is down: readings stay buffered.
    pub fn frames(&mut self, link: Link) -> Vec<FrameBytes, MAX_FRAMES_PER_SECOND> {
        let mut out = Vec::new();
        while link == Link::Up && !out.is_full() {
            let Some(reading) = self.buffer.pop_front() else { break };
            let frame = Frame {
                node_id: self.id,
                counter: self.counter,
                reading,
            };
            self.counter += 1;
            // Cannot fail: the loop stops when `out` is full.
            let _ = out.push(frame.seal(&self.key));
        }
        out
    }

    /// Readings waiting to be sent.
    pub fn buffered(&self) -> usize {
        self.buffer.len()
    }

    /// Readings dropped because the buffer overflowed during an outage.
    pub fn lost_readings(&self) -> u32 {
        self.lost
    }
}

fn to_reading(timestamp_ms: u64, levels: &Levels, env: &EnvSample) -> Reading {
    Reading {
        timestamp_ms,
        temperature_centi_c: fixed_i16(env.temperature_c * 100.0),
        humidity_deci_pct: fixed_u16(env.humidity_pct * 10.0),
        laeq_centi_db: fixed_u16(levels.laeq_db * 100.0),
        lafmax_centi_db: fixed_u16(levels.lafmax_db * 100.0),
        lcpeak_centi_db: fixed_u16(levels.lcpeak_db * 100.0),
        co2_ppm: fixed_u16(env.co2_ppm),
        illuminance_lux: fixed_u32(env.illuminance_lux),
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "float to int `as` saturates, NaN gives 0"
)]
fn fixed_i16(x: f32) -> i16 {
    libm::roundf(x) as i16
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "float to int `as` saturates, NaN gives 0"
)]
fn fixed_u16(x: f32) -> u16 {
    libm::roundf(x) as u16
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "float to int `as` saturates, NaN gives 0"
)]
fn fixed_u32(x: f32) -> u32 {
    libm::roundf(x) as u32
}

#[cfg(test)]
mod tests {
    use super::{BUFFER_READINGS, EnvSample, Link, MAX_FRAMES_PER_SECOND, Node};
    use wm_shared::SigningKey;
    use wm_shared::frame::{Frame, MAX_FRAME_LEN, UnverifiedFrame};

    fn node() -> Node {
        Node::new(3, SigningKey::from_bytes(&[9; 32]), 100)
    }

    fn env() -> EnvSample {
        EnvSample {
            temperature_c: 19.5,
            humidity_pct: 45.5,
            co2_ppm: 830.0,
            illuminance_lux: 420.0,
        }
    }

    fn open(bytes: &[u8]) -> Frame {
        UnverifiedFrame::decode(bytes)
            .unwrap()
            .verify(&SigningKey::from_bytes(&[9; 32]).verifying_key())
            .unwrap()
    }

    fn run_seconds(n: &mut Node, from_s: u64, count: u64) {
        for s in from_s..from_s + count {
            n.push_audio(&vec![0.02; 4_800]);
            n.end_second(s * 1000, &env());
        }
    }

    mod wm_fun_01 {
        use super::{Link, env, node, open};

        #[test]
        fn each_second_yields_one_frame_with_all_seven_quantities() {
            let mut n = node();
            n.push_audio(&vec![0.2; 48_000]);
            n.end_second(5_000, &env());
            let frames = n.frames(Link::Up);
            assert_eq!(frames.len(), 1, "one frame per second");
            let r = open(frames[0].as_bytes()).reading;
            assert_eq!(r.timestamp_ms, 5_000);
            assert_eq!(r.temperature_centi_c, 1_950);
            assert_eq!(r.humidity_deci_pct, 455);
            assert_eq!(r.co2_ppm, 830);
            assert_eq!(r.illuminance_lux, 420);
            assert!(
                r.laeq_centi_db > 0 && r.lafmax_centi_db > 0 && r.lcpeak_centi_db > 0,
                "levels set"
            );
        }
    }

    mod wm_fun_07 {
        use super::{BUFFER_READINGS, Link, MAX_FRAMES_PER_SECOND, node, open, run_seconds};

        #[test]
        fn readings_from_an_outage_arrive_oldest_first_after_reconnect() {
            let mut n = node();
            run_seconds(&mut n, 0, 30);
            assert!(n.frames(Link::Down).is_empty(), "nothing sent while the link is down");
            let mut times = Vec::new();
            while n.buffered() > 0 {
                let batch = n.frames(Link::Up);
                assert!(batch.len() <= MAX_FRAMES_PER_SECOND, "paced");
                times.extend(batch.iter().map(|f| open(f.as_bytes()).reading.timestamp_ms));
            }
            let expected: Vec<u64> = (0..30).map(|s| s * 1000).collect();
            assert_eq!(times, expected);
            assert_eq!(n.lost_readings(), 0);
        }

        #[test]
        fn a_longer_outage_keeps_the_newest_600_and_counts_the_rest() {
            let mut n = node();
            run_seconds(&mut n, 0, 650);
            assert_eq!(n.buffered(), BUFFER_READINGS);
            assert_eq!(n.lost_readings(), 50);
            // The same buffer against the goal for the real device (requirements/step-2.csv).
            let minutes = f64::from(u32::try_from(n.buffered()).unwrap()) / 60.0;
            wm_evidence::record("WM-HW-01", "buffer_minutes", minutes, "wm-node node::tests::wm_fun_07").unwrap();
            let first = open(n.frames(Link::Up)[0].as_bytes()).reading.timestamp_ms;
            assert_eq!(first, 50_000, "oldest kept reading is second 50");
        }
    }

    mod wm_sec_03 {
        use super::{Link, node, open, run_seconds};

        #[test]
        fn counter_increases_by_one_per_frame() {
            let mut n = node();
            run_seconds(&mut n, 0, 7);
            let counters: Vec<u64> = std::iter::from_fn(|| {
                let b = n.frames(Link::Up);
                (!b.is_empty()).then_some(b)
            })
            .flatten()
            .map(|f| open(f.as_bytes()).counter)
            .collect();
            assert_eq!(counters, (100..107).collect::<Vec<_>>());
        }
    }

    mod wm_sec_06 {
        use super::{Link, MAX_FRAME_LEN, env, node};

        #[test]
        fn a_full_second_of_loud_audio_leaves_the_node_as_one_short_frame() {
            let mut n = node();
            let audio: Vec<f32> = (0..48_000u16).map(|i| f32::from(i % 200) - 100.0).collect();
            n.push_audio(&audio);
            n.end_second(1_000, &env());
            let frames = n.frames(Link::Up);
            assert_eq!(frames.len(), 1, "one frame");
            assert!(frames[0].as_bytes().len() <= MAX_FRAME_LEN, "no room for samples");
        }
    }

    mod wm_perf_04 {
        use super::Node;

        #[test]
        fn node_state_fits_the_ram_budget() {
            let bytes = core::mem::size_of::<Node>();
            wm_evidence::record(
                "WM-PERF-04",
                "node_ram_bytes",
                f64::from(u32::try_from(bytes).unwrap()),
                "wm-node node::tests::wm_perf_04",
            )
            .unwrap();
            assert!(bytes <= 32 * 1024, "node state is {bytes} bytes");
        }
    }
}
