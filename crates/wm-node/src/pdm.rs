//! Microphone bits to samples: a digital MEMS microphone sends one bit per clock (PDM), and the level code needs
//! samples at 48 kHz ([`crate::dsp`]).
//!
//! Two low-pass stages, each keeping one value in eight, take the 3.072 MHz bit stream to 48 kHz: a fourth-order
//! sinc filter run from lookup tables, eight bits at a time, then a 128-tap Blackman-windowed filter that cuts at
//! 24 kHz. The response is flat to 8 kHz, where the weighting filters are specified (WM-FUN-02, WM-FUN-03), and
//! sound above 33 kHz doesn't fold back. Nothing is kept beyond the filters' own history (WM-SEC-06).

use core::f64::consts::PI;

use crate::dsp::SAMPLE_RATE_HZ;

/// 16-bit words of microphone data that make one sample.
pub const WORDS_PER_SAMPLE: usize = 4;
/// Microphone clock for [`SAMPLE_RATE_HZ`]: 64 bits per sample.
pub const BIT_CLOCK_HZ: u32 = SAMPLE_RATE_HZ * 64;

/// Length of the first stage: four 8-long averages in a row.
const SINC_TAPS: usize = 29;
const TAPS: usize = 128;

/// Turns microphone bits into samples. Full scale is -1 to 1.
#[derive(Clone, Debug)]
pub struct PdmDecimator {
    /// Contribution of each value of each byte in `bits` to the first stage's output.
    tables: [[f32; 256]; 4],
    /// The last 32 bits, newest in the lowest place.
    bits: u32,
    taps: [f32; TAPS],
    /// First-stage output, written twice [`TAPS`] apart so that the last [`TAPS`] values are always in one piece.
    history: [f32; 2 * TAPS],
    next: usize,
}

impl Default for PdmDecimator {
    fn default() -> Self {
        Self::new()
    }
}

impl PdmDecimator {
    /// A decimator with an empty history. Its first two or three milliseconds of output are start-up noise.
    pub fn new() -> Self {
        Self {
            tables: sinc_tables(),
            bits: 0,
            taps: low_pass(),
            history: [0.0; 2 * TAPS],
            next: 0,
        }
    }

    /// One sample from the next 64 microphone bits. The first bit is the highest bit of the first word.
    pub fn sample(&mut self, words: [u16; WORDS_PER_SAMPLE]) -> f32 {
        for byte in words.into_iter().flat_map(u16::to_be_bytes) {
            self.bits = (self.bits << 8) | u32::from(byte);
            let parts = self.bits.to_le_bytes();
            let value = self.tables.iter().zip(parts).map(|(t, b)| t[usize::from(b)]).sum();
            self.history[self.next] = value;
            self.history[self.next + TAPS] = value;
            self.next = (self.next + 1) % TAPS;
        }
        let window = &self.history[self.next..self.next + TAPS];
        window.iter().zip(&self.taps).map(|(x, h)| x * h).sum()
    }
}

/// Sound pressure in Pa at digital full scale, for a microphone with this sensitivity (dBFS for a 1 kHz tone at
/// 94 dB SPL, from its data sheet). Multiply samples by it before [`crate::Node::push_audio`].
pub fn full_scale_pa(sensitivity_dbfs: f32) -> f32 {
    // A sine that reaches full scale reads 0 dBFS, and its peak is sqrt(2) times its RMS.
    20e-6 * core::f32::consts::SQRT_2 * libm::powf(10.0, (94.0 - sensitivity_dbfs) / 20.0)
}

fn sinc_tables() -> [[f32; 256]; 4] {
    let mut taps = [0.0f32; 32];
    taps[0] = 1.0;
    for _ in 0..4 {
        let input = taps;
        for (i, tap) in taps.iter_mut().enumerate() {
            *tap = input[i.saturating_sub(7)..=i].iter().sum::<f32>() / 8.0;
        }
    }
    debug_assert!(
        taps[SINC_TAPS..].iter().all(|&t| t == 0.0),
        "the filter fits the 32-bit window"
    );
    let mut tables = [[0.0; 256]; 4];
    for (table, taps) in tables.iter_mut().zip(taps.as_chunks::<8>().0) {
        for (byte, sum) in table.iter_mut().enumerate() {
            // A one pushes up, a zero pulls down.
            let signed = |(i, tap): (usize, &f32)| if byte >> i & 1 == 1 { *tap } else { -*tap };
            *sum = taps.iter().enumerate().map(signed).sum();
        }
    }
    tables
}

/// Windowed-sinc low-pass at half of [`SAMPLE_RATE_HZ`], running at eight times that rate.
fn low_pass() -> [f32; TAPS] {
    let mut taps = [0.0f64; TAPS];
    let mut n = 0.0;
    for tap in &mut taps {
        // Even length: the middle falls between two taps, so `t` is never 0.
        let t = n - 63.5;
        let window = 0.42 - 0.5 * libm::cos(2.0 * PI * n / 127.0) + 0.08 * libm::cos(4.0 * PI * n / 127.0);
        *tap = window * libm::sin(PI * t / 8.0) / (PI * t);
        n += 1.0;
    }
    let sum: f64 = taps.iter().sum();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "filter coefficients are designed in f64 and run in f32"
    )]
    taps.map(|t| (t / sum) as f32)
}

#[cfg(test)]
mod tests {
    use super::{BIT_CLOCK_HZ, PdmDecimator, WORDS_PER_SAMPLE, full_scale_pa};
    use crate::dsp::{LevelMeter, Levels, SAMPLE_RATE_HZ};
    use core::f64::consts::PI;

    /// Microphone stand-in: a second-order sigma-delta modulator turns a sine into bits.
    struct Microphone {
        amplitude: f64,
        freq: f64,
        bit: u32,
        sums: [f64; 2],
    }

    impl Microphone {
        fn new(freq: f64, amplitude: f64) -> Self {
            Self {
                amplitude,
                freq,
                bit: 0,
                sums: [0.0; 2],
            }
        }

        fn words(&mut self) -> [u16; WORDS_PER_SAMPLE] {
            [0; WORDS_PER_SAMPLE].map(|_: u16| {
                (0..16).fold(0, |word, _| {
                    let t = f64::from(self.bit) / f64::from(BIT_CLOCK_HZ);
                    self.bit += 1;
                    let input = self.amplitude * (2.0 * PI * self.freq * t).sin();
                    let out = if self.sums[1] >= 0.0 { 1.0 } else { -1.0 };
                    self.sums[0] += input - out;
                    self.sums[1] += self.sums[0] - out;
                    word << 1 | u16::from(out > 0.0)
                })
            })
        }
    }

    /// RMS of the samples over 100 ms of a sine, after 100 ms to settle. Needs a multiple of 10 Hz (whole periods).
    fn rms(freq: f64, amplitude: f64) -> f64 {
        let mut mic = Microphone::new(freq, amplitude);
        let mut pdm = PdmDecimator::new();
        let n = SAMPLE_RATE_HZ / 10;
        for _ in 0..n {
            pdm.sample(mic.words());
        }
        let sum: f64 = (0..n).map(|_| f64::from(pdm.sample(mic.words())).powi(2)).sum();
        (sum / f64::from(n)).sqrt()
    }

    fn db(ratio: f64) -> f64 {
        20.0 * ratio.log10()
    }

    #[test]
    fn sine_keeps_its_level_up_to_8_khz() {
        for freq in [30.0, 100.0, 1000.0, 4000.0, 8000.0] {
            let error = db(rms(freq, 0.25) / (0.25 / 2f64.sqrt()));
            assert!(error.abs() < 0.1, "{freq} Hz is off by {error:.3} dB");
        }
    }

    #[test]
    fn ultrasound_does_not_fold_into_the_audible_range() {
        // At 48 kHz, 40 kHz would show up as 8 kHz.
        let left = db(rms(40_000.0, 0.25) / (0.25 / 2f64.sqrt()));
        assert!(left < -60.0, "40 kHz still at {left:.1} dB");
    }

    #[test]
    fn level_of_a_94_db_tone_comes_out_through_the_meter() {
        // The data sheet's definition: 94 dB SPL at 1 kHz reads the sensitivity, here -26 dBFS.
        let amplitude = 10f64.powf(-26.0 / 20.0);
        let mut mic = Microphone::new(1000.0, amplitude);
        let (mut pdm, mut meter) = (PdmDecimator::new(), LevelMeter::new());
        let mut second = || -> Levels {
            for _ in 0..SAMPLE_RATE_HZ {
                meter.push(&[pdm.sample(mic.words()) * full_scale_pa(-26.0)]);
            }
            meter.finish_second()
        };
        second();
        let levels = second();
        assert!((levels.laeq_db - 94.0).abs() < 0.1, "L_Aeq {}", levels.laeq_db);
    }

    #[test]
    fn stuck_microphone_reads_silence() {
        for stuck in [0, u16::MAX] {
            let (mut pdm, mut meter) = (PdmDecimator::new(), LevelMeter::new());
            let mut level = 0.0;
            for _ in 0..3 {
                for _ in 0..SAMPLE_RATE_HZ {
                    meter.push(&[pdm.sample([stuck; WORDS_PER_SAMPLE]) * full_scale_pa(-26.0)]);
                }
                level = meter.finish_second().laeq_db;
            }
            assert!(level < 10.0, "stuck at {stuck}: {level} dB");
        }
    }
}
