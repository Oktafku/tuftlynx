//! Smoke test of the node core on an STM32F407 Discovery board (STM32F407G-DISC1, older name STM32F4DISCOVERY).
//!
//! Every second it turns the on-board microphone's bits into sound levels, builds a signed frame with the same code
//! the gateway trusts, decodes the frame and checks its signature. The result goes to the debug log and the LEDs.
//! There is no network here, and no sensor but the microphone: the other values in the frame are zero.
#![no_std]
#![no_main]
#![expect(
    clippy::used_underscore_binding,
    reason = "the executor's main macro uses the spawner argument this test doesn't need"
)]

use defmt::{error, info, warn};
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::i2s::{ClockPolarity, Config as I2sConfig, Format, I2S, Standard};
use embassy_stm32::rcc::{
    AHBPrescaler, APBPrescaler, Hse, HseMode, Pll, PllMul, PllPDiv, PllPreDiv, PllQDiv, PllRDiv, PllSource, Sysclk,
};
use embassy_stm32::rng::Rng;
use embassy_stm32::time::Hertz;
use embassy_stm32::{Config, bind_interrupts, dma, peripherals, rng};
use embassy_time::{Duration, Instant};
use panic_probe as _;
use static_cell::ConstStaticCell;
use wm_node::pdm::{BIT_CLOCK_HZ, PdmDecimator, WORDS_PER_SAMPLE, full_scale_pa};
use wm_node::{EnvSample, Link, Node};
use wm_shared::SigningKey;
use wm_shared::frame::{Reading, UnverifiedFrame};

bind_interrupts!(struct Irqs {
    DMA1_STREAM3 => dma::InterruptHandler<peripherals::DMA1_CH3>;
    RNG => rng::InterruptHandler<peripherals::RNG>;
});

/// Both microphones ST has fitted (MP45DT02, later IMP34DT05) give -26 dBFS at 94 dB SPL, within 3 dB.
const SENSITIVITY_DBFS: f32 = -26.0;
/// Samples handled at a time: 10 ms.
const BLOCK_SAMPLES: usize = 480;
const BLOCKS_PER_SECOND: u32 = 100;
/// Room for 128 ms of microphone bits, because signing and checking a frame holds up the sound processing.
const MIC_BUFFER_WORDS: usize = 24_576;
/// A working microphone in a quiet room stays above this (its own noise alone is about 30 dB); a dead one reads 0.
const SILENT_CENTI_DB: u16 = 1_500;
/// Lights the orange LED: a clap or a loud voice near the board.
const LOUD_CENTI_DB: u16 = 8_000;
/// Good seconds in a row that count as a pass.
const SECONDS_TO_PASS: u32 = 10;

static MIC_BUFFER: ConstStaticCell<[u16; MIC_BUFFER_WORDS]> = ConstStaticCell::new([0; MIC_BUFFER_WORDS]);

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(clocks());
    // Green: last second was good. Orange: loud. Red: last second failed.
    let mut green = Output::new(p.PD12, Level::Low, Speed::Low);
    let mut orange = Output::new(p.PD13, Level::Low, Speed::Low);
    let mut red = Output::new(p.PD14, Level::Low, Speed::Low);
    info!("Tuftlynx smoke test on the STM32F407 Discovery");

    // A new key at every start, never stored: this firmware holds no key that could be copied (WM-SEC-01).
    let mut seed = [0; 32];
    Rng::new(p.RNG, Irqs).fill_bytes(&mut seed);
    let key = SigningKey::from_bytes(&seed);
    let public_key = key.verifying_key();
    let mut node = Node::new(1, key, 1);

    let mut config = I2sConfig::default();
    // The microphone sends bits, not samples. Reading them as 32-bit stereo frames gives the clock it needs.
    config.frequency = Hertz(BIT_CLOCK_HZ / 32);
    config.format = Format::Data16Channel16;
    config.standard = Standard::MsbFirst;
    config.clock_polarity = ClockPolarity::IdleHigh;
    config.master_clock = false;
    let mut mic = I2S::new_rxonly_nomck(
        p.SPI2,
        p.PC3,
        p.PB12, // word select: not connected on the board
        p.PB10,
        p.DMA1_CH3,
        MIC_BUFFER.take(),
        Irqs,
        config,
    );
    mic.start();

    let mut pdm = PdmDecimator::new();
    let gain = full_scale_pa(SENSITIVITY_DBFS);
    let mut words = [0; BLOCK_SAMPLES * WORDS_PER_SAMPLE];
    let mut samples = [0.0; BLOCK_SAMPLES];
    let mut good = 0;

    for second in 0u32.. {
        let mut sound_time = Duration::from_ticks(0);
        let mut overrun = false;
        for _ in 0..BLOCKS_PER_SECOND {
            overrun |= mic.read(&mut words).await.is_err();
            let start = Instant::now();
            for (sample, bits) in samples.iter_mut().zip(words.as_chunks().0) {
                *sample = pdm.sample(*bits) * gain;
            }
            node.push_audio(&samples);
            sound_time += start.elapsed();
        }
        node.end_second(Instant::now().as_millis(), &EnvSample::default());
        let start = Instant::now();
        let frames = node.frames(Link::Up);
        let sign_time = start.elapsed();
        if second == 0 {
            info!("first second skipped: the microphone is starting up");
            continue;
        }

        let start = Instant::now();
        let reading = frames
            .first()
            .and_then(|frame| UnverifiedFrame::decode(frame.as_bytes()).ok()?.verify(&public_key).ok())
            .map(|frame| frame.reading);
        let check_time = start.elapsed();

        if overrun {
            warn!("{}: sound was lost, the processor could not keep up", second);
        }
        let ok = report(second, reading) && !overrun;
        info!(
            "   processor: sound {} ms of each second, signing {} ms, checking {} ms",
            sound_time.as_millis(),
            sign_time.as_millis(),
            check_time.as_millis()
        );
        green.set_level(ok.into());
        red.set_level((!ok).into());
        orange.set_level(reading.is_some_and(|r| r.lafmax_centi_db >= LOUD_CENTI_DB).into());
        good = if ok { good + 1 } else { 0 };
        if good == SECONDS_TO_PASS {
            info!("SMOKE TEST PASSED: {} good seconds in a row", SECONDS_TO_PASS);
        }
    }
}

/// Logs one second's reading and says whether it is a believable one.
fn report(second: u32, reading: Option<Reading>) -> bool {
    let Some(r) = reading else {
        error!("{}: no frame, or its signature is wrong", second);
        return false;
    };
    info!(
        "{}: L_Aeq {} dB, L_AFmax {} dB, L_Cpeak {} dB (indicative), signature ok",
        second,
        f32::from(r.laeq_centi_db) / 100.0,
        f32::from(r.lafmax_centi_db) / 100.0,
        f32::from(r.lcpeak_centi_db) / 100.0
    );
    let silent = r.laeq_centi_db < SILENT_CENTI_DB;
    if silent {
        warn!("{}: the microphone is silent", second);
    }
    !silent
}

/// 168 MHz from the board's 8 MHz crystal, 48 MHz for the random number generator, 172 MHz for the microphone clock.
fn clocks() -> Config {
    let mut config = Config::default();
    config.rcc.hse = Some(Hse {
        freq: Hertz(8_000_000),
        mode: HseMode::Oscillator,
    });
    config.rcc.pll_src = PllSource::HSE;
    config.rcc.pll = Some(Pll {
        prediv: PllPreDiv::DIV8,
        mul: PllMul::MUL336,
        divp: Some(PllPDiv::DIV2),
        divq: Some(PllQDiv::DIV7),
        divr: None,
    });
    // 172 MHz / 56 = 3.0714 MHz, 0.02 % below the microphone clock the filters are designed for.
    config.rcc.plli2s = Some(Pll {
        prediv: PllPreDiv::DIV8,
        mul: PllMul::MUL344,
        divp: None,
        divq: None,
        divr: Some(PllRDiv::DIV2),
    });
    config.rcc.ahb_pre = AHBPrescaler::DIV1;
    config.rcc.apb1_pre = APBPrescaler::DIV4;
    config.rcc.apb2_pre = APBPrescaler::DIV2;
    config.rcc.sys = Sysclk::PLL1_P;
    config
}
