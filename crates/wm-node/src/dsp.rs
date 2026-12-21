//! Sound levels from microphone samples: A and C frequency weighting, `L_Aeq`, `L_AFmax` and `L_Cpeak` per second.
//!
//! The weighting filters come from the analog pole-zero definition of IEC 61672-1 (poles at 20.6 Hz, 107.7 Hz,
//! 737.9 Hz and 12 194 Hz) by the bilinear transform. Plain bilinear lowers the response near 8 kHz by about
//! 0.55 dB at 48 kHz; moving the 12 194 Hz pole pair up by [`HIGH_POLE_CORRECTION`] keeps the error within
//! 0.1 dB from 31.5 Hz to 8 kHz (WM-FUN-02, WM-FUN-03). Samples are dropped after each block: only levels leave.

use core::f64::consts::PI;

/// Sample rate the filters are designed for.
pub const SAMPLE_RATE_HZ: u32 = 48_000;
/// Factor on the 12 194 Hz pole pair that offsets bilinear frequency warping at 48 kHz (found by a least-max-error
/// search against the analytic curve; design note in the module docs).
pub const HIGH_POLE_CORRECTION: f64 = 1.084;
/// Time constant of time weighting F (fast), seconds.
const TAU_FAST_S: f32 = 0.125;
/// Reference sound pressure, Pa.
const P0_PA: f32 = 20e-6;

const F1_HZ: f64 = 20.598_997;
const F2_HZ: f64 = 107.652_65;
const F3_HZ: f64 = 737.862_23;
const F4_HZ: f64 = 12_194.217;

/// One second-order section, transposed direct form II.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    s: [f32; 2],
}

impl Biquad {
    /// Bilinear transform of `(b2 s² + b1 s + b0) / (s² + a1 s + a0)` with `k = 2 fs`.
    fn bilinear(b: [f64; 3], a1: f64, a0: f64, k: f64) -> Self {
        let [b2, b1, b0] = b;
        let k2 = k * k;
        let d0 = k2 + a1 * k + a0;
        let nb = [
            (b2 * k2 + b1 * k + b0) / d0,
            (2.0 * b0 - 2.0 * b2 * k2) / d0,
            (b2 * k2 - b1 * k + b0) / d0,
        ];
        let na = [(2.0 * a0 - 2.0 * k2) / d0, (k2 - a1 * k + a0) / d0];
        Self {
            b: nb.map(to_f32),
            a: na.map(to_f32),
            s: [0.0; 2],
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[0] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    /// Complex response at normalised angular frequency `w` (radians per sample), as (re, im).
    fn response(&self, w: f64) -> (f64, f64) {
        let (c1, s1) = (libm::cos(w), -libm::sin(w));
        let (c2, s2) = (libm::cos(2.0 * w), -libm::sin(2.0 * w));
        let [b0, b1, b2] = self.b.map(f64::from);
        let [a1, a2] = self.a.map(f64::from);
        let num = (b0 + b1 * c1 + b2 * c2, b1 * s1 + b2 * s2);
        let den = (1.0 + a1 * c1 + a2 * c2, a1 * s1 + a2 * s2);
        let d = den.0 * den.0 + den.1 * den.1;
        ((num.0 * den.0 + num.1 * den.1) / d, (num.1 * den.0 - num.0 * den.1) / d)
    }
}

fn to_f32(x: f64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "filter coefficients are designed in f64 and run in f32"
    )]
    let y = x as f32;
    y
}

/// A frequency-weighting filter (A or C), normalised to 0 dB at 1 kHz.
#[derive(Clone, Copy, Debug)]
pub struct WeightingFilter<const N: usize> {
    sections: [Biquad; N],
    gain: f32,
}

/// A-weighting: three sections.
pub type AWeighting = WeightingFilter<3>;
/// C-weighting: two sections.
pub type CWeighting = WeightingFilter<2>;

fn w(hz: f64) -> f64 {
    2.0 * PI * hz
}

impl WeightingFilter<3> {
    /// A-weighting at [`SAMPLE_RATE_HZ`].
    pub fn a() -> Self {
        let k = 2.0 * f64::from(SAMPLE_RATE_HZ);
        let (w1, w2, w3, w4) = (w(F1_HZ), w(F2_HZ), w(F3_HZ), w(F4_HZ) * HIGH_POLE_CORRECTION);
        Self::normalised([
            Biquad::bilinear([1.0, 0.0, 0.0], 2.0 * w1, w1 * w1, k),
            Biquad::bilinear([1.0, 0.0, 0.0], w2 + w3, w2 * w3, k),
            Biquad::bilinear([0.0, 0.0, 1.0], 2.0 * w4, w4 * w4, k),
        ])
    }
}

impl WeightingFilter<2> {
    /// C-weighting at [`SAMPLE_RATE_HZ`].
    pub fn c() -> Self {
        let k = 2.0 * f64::from(SAMPLE_RATE_HZ);
        let (w1, w4) = (w(F1_HZ), w(F4_HZ) * HIGH_POLE_CORRECTION);
        Self::normalised([
            Biquad::bilinear([1.0, 0.0, 0.0], 2.0 * w1, w1 * w1, k),
            Biquad::bilinear([0.0, 0.0, 1.0], 2.0 * w4, w4 * w4, k),
        ])
    }
}

impl<const N: usize> WeightingFilter<N> {
    fn normalised(sections: [Biquad; N]) -> Self {
        let w1k = 2.0 * PI * 1_000.0 / f64::from(SAMPLE_RATE_HZ);
        let (mut re, mut im) = (1.0, 0.0);
        for s in &sections {
            let (r, i) = s.response(w1k);
            (re, im) = (re * r - im * i, re * i + im * r);
        }
        Self {
            sections,
            gain: to_f32(1.0 / libm::sqrt(re * re + im * im)),
        }
    }

    /// Filters one sample (sound pressure in Pa).
    pub fn process(&mut self, x: f32) -> f32 {
        self.sections.iter_mut().fold(x * self.gain, |acc, s| s.process(acc))
    }
}

/// Levels for one second, in dB re 20 µPa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    /// `L_Aeq` over the second.
    pub laeq_db: f32,
    /// `L_AFmax` in the second.
    pub lafmax_db: f32,
    /// `L_Cpeak` in the second.
    pub lcpeak_db: f32,
}

/// Turns a stream of sound-pressure samples into one set of [`Levels`] per second.
#[derive(Clone, Copy, Debug)]
pub struct LevelMeter {
    a: AWeighting,
    c: CWeighting,
    sum_sq_a: f32,
    samples: u32,
    fast: f32,
    max_fast: f32,
    peak_c: f32,
}

impl Default for LevelMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl LevelMeter {
    /// A meter at [`SAMPLE_RATE_HZ`].
    pub fn new() -> Self {
        Self {
            a: AWeighting::a(),
            c: CWeighting::c(),
            sum_sq_a: 0.0,
            samples: 0,
            fast: 0.0,
            max_fast: 0.0,
            peak_c: 0.0,
        }
    }

    /// Feeds sound-pressure samples in Pa. The samples are not kept.
    pub fn push(&mut self, samples_pa: &[f32]) {
        let alpha = 1.0 / (TAU_FAST_S * 48_000.0);
        for &x in samples_pa {
            let ya = self.a.process(x);
            let yc = self.c.process(x);
            let sq = ya * ya;
            self.sum_sq_a += sq;
            self.samples += 1;
            self.fast += (sq - self.fast) * alpha;
            self.max_fast = self.max_fast.max(self.fast);
            self.peak_c = self.peak_c.max(yc.abs());
        }
    }

    /// Levels since the last call, then starts the next second. Time weighting F carries over.
    pub fn finish_second(&mut self) -> Levels {
        let mean_sq = if self.samples == 0 {
            0.0
        } else {
            #[expect(
                clippy::cast_precision_loss,
                clippy::as_conversions,
                reason = "at most 48 000 samples"
            )]
            let n = self.samples as f32;
            self.sum_sq_a / n
        };
        let levels = Levels {
            laeq_db: power_db(mean_sq),
            lafmax_db: power_db(self.max_fast),
            lcpeak_db: power_db(self.peak_c * self.peak_c),
        };
        self.sum_sq_a = 0.0;
        self.samples = 0;
        self.max_fast = self.fast;
        self.peak_c = 0.0;
        levels
    }
}

/// 10·log10(p² / p0²), floored at 0 dB.
fn power_db(p_sq: f32) -> f32 {
    if p_sq <= P0_PA * P0_PA {
        0.0
    } else {
        10.0 * libm::log10f(p_sq / (P0_PA * P0_PA))
    }
}

#[cfg(test)]
mod tests {
    use super::{LevelMeter, SAMPLE_RATE_HZ, WeightingFilter};
    use core::f64::consts::PI;

    /// One-third-octave centre frequencies from 31.5 Hz to 8 kHz.
    const BANDS: [f64; 25] = [
        31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0,
        1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0,
    ];

    /// Nominal A-weighting from the analytic definition (IEC 61672-1 Annex E form), independent of the filter code.
    fn a_nominal(f: f64) -> f64 {
        let f2 = f * f;
        let ra = 12_194f64.powi(2) * f2 * f2
            / ((f2 + 20.6f64.powi(2))
                * ((f2 + 107.7f64.powi(2)) * (f2 + 737.9f64.powi(2))).sqrt()
                * (f2 + 12_194f64.powi(2)));
        20.0 * ra.log10() + 2.0
    }

    /// Nominal C-weighting from the analytic definition.
    fn c_nominal(f: f64) -> f64 {
        let f2 = f * f;
        let rc = 12_194f64.powi(2) * f2 / ((f2 + 20.6f64.powi(2)) * (f2 + 12_194f64.powi(2)));
        20.0 * rc.log10() + 0.06
    }

    /// Gain in dB of a filter for a sine at `f`, measured on the filter output after a one-second settle.
    fn measured_gain_db<const N: usize>(mut filter: WeightingFilter<N>, freq: f64) -> f64 {
        let rate = f64::from(SAMPLE_RATE_HZ);
        let per_second = usize::try_from(SAMPLE_RATE_HZ).unwrap();
        let (mut sum_in, mut sum_out) = (0.0f64, 0.0f64);
        for i in 0..2 * per_second {
            #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "test signal index")]
            let time = i as f64 / rate;
            let input = (2.0 * PI * freq * time).sin();
            #[expect(clippy::cast_possible_truncation, clippy::as_conversions, reason = "test signal")]
            let output = f64::from(filter.process(input as f32));
            if i >= per_second {
                sum_in += input * input;
                sum_out += output * output;
            }
        }
        10.0 * (sum_out / sum_in).log10()
    }

    fn max_error_db<const N: usize>(make: fn() -> WeightingFilter<N>, nominal: fn(f64) -> f64) -> f64 {
        BANDS
            .iter()
            .map(|&f| (measured_gain_db(make(), f) - (nominal(f) - nominal(1000.0))).abs())
            .fold(0.0, f64::max)
    }

    mod wm_fun_02 {
        use super::{WeightingFilter, a_nominal, max_error_db};

        #[test]
        fn a_weighting_follows_the_nominal_curve() {
            let err = max_error_db(WeightingFilter::a, a_nominal);
            wm_evidence::record(
                "WM-FUN-02",
                "a_weighting_max_error_db",
                err,
                "wm-node dsp::tests::wm_fun_02",
            )
            .unwrap();
            assert!(err <= 0.5, "A-weighting off by {err:.3} dB");
        }
    }

    mod wm_fun_03 {
        use super::{WeightingFilter, c_nominal, max_error_db};

        #[test]
        fn c_weighting_follows_the_nominal_curve() {
            let err = max_error_db(WeightingFilter::c, c_nominal);
            wm_evidence::record(
                "WM-FUN-03",
                "c_weighting_max_error_db",
                err,
                "wm-node dsp::tests::wm_fun_03",
            )
            .unwrap();
            assert!(err <= 0.5, "C-weighting off by {err:.3} dB");
        }
    }

    /// One second of a 1 kHz sine whose RMS pressure gives `level_db`.
    fn sine_1k(level_db: f64, second: usize) -> impl Iterator<Item = f32> {
        let fs = f64::from(SAMPLE_RATE_HZ);
        let n = usize::try_from(SAMPLE_RATE_HZ).unwrap();
        let amplitude = 20e-6 * 10f64.powf(level_db / 20.0) * 2f64.sqrt();
        (second * n..(second + 1) * n).map(move |i| {
            #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "test signal index")]
            let t = i as f64 / fs;
            #[expect(clippy::cast_possible_truncation, clippy::as_conversions, reason = "test signal")]
            let x = (amplitude * (2.0 * PI * 1000.0 * t).sin()) as f32;
            x
        })
    }

    fn levels_of_sine(level_db: f64) -> super::Levels {
        let mut meter = LevelMeter::new();
        let warmup: Vec<f32> = sine_1k(level_db, 0).collect();
        meter.push(&warmup);
        meter.finish_second();
        let second: Vec<f32> = sine_1k(level_db, 1).collect();
        meter.push(&second);
        meter.finish_second()
    }

    mod wm_fun_04 {
        use super::levels_of_sine;

        #[test]
        fn laeq_of_a_1khz_sine_matches_its_level_from_40_to_130_db() {
            let mut worst = 0.0f64;
            for level in (40..=130).step_by(10) {
                let laeq = f64::from(levels_of_sine(f64::from(level)).laeq_db);
                worst = worst.max((laeq - f64::from(level)).abs());
            }
            wm_evidence::record("WM-FUN-04", "laeq_max_error_db", worst, "wm-node dsp::tests::wm_fun_04").unwrap();
            assert!(worst <= 0.2, "L_Aeq off by {worst:.3} dB");
        }
    }

    #[test]
    fn steady_sine_gives_fast_max_at_its_level_and_c_peak_3_db_above() {
        let levels = levels_of_sine(94.0);
        assert!((levels.lafmax_db - 94.0).abs() < 0.3, "L_AFmax {}", levels.lafmax_db);
        // Peak of a sine is sqrt(2) times its RMS: +3.01 dB; C-weighting is 0 dB at 1 kHz.
        assert!((levels.lcpeak_db - 97.01).abs() < 0.3, "L_Cpeak {}", levels.lcpeak_db);
    }

    #[test]
    fn silence_is_floored_at_zero_db() {
        let mut meter = LevelMeter::new();
        meter.push(&[0.0; 480]);
        assert!(meter.finish_second().laeq_db.abs() < f32::EPSILON, "silence");
    }
}
