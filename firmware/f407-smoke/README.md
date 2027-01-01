# Smoke test on an STM32F407 Discovery board

A first run of the node core on real hardware. Every second the board turns its microphone's bits into sound levels,
builds a signed frame with the same code the gateway trusts, decodes it again and checks the signature. It passes after
10 good seconds in a row.

It is not the node of step 2. There is no network, no stored key (a new one is made at every start) and no sensor but
the microphone: temperature, humidity, CO2 and light in the frame are zero. The levels are indicative, and the
microphone's own tolerance is 3 dB. No sound leaves the board, only levels (WM-SEC-06).

## You need

- An STM32F407G-DISC1 or the older STM32F4DISCOVERY. The chip's label starts with `STM32F407VG`. The F411 and F429
  Discovery boards won't work.
- A USB cable with a mini-B plug, in the board's ST-LINK connector (CN1, on the short edge away from the audio jack).
- Rust (the toolchain installs itself) and [probe-rs](https://github.com/probe-rs/probe-rs), which writes the program
  to the board and shows its log. Its [releases page](https://github.com/probe-rs/probe-rs/releases/latest) has the
  installer for Windows, macOS and Linux. On Linux it also needs its
  [udev rule](https://probe.rs/docs/getting-started/probe-setup/); on Windows, ST's ST-LINK driver.

## Run it

```bash
cd firmware/f407-smoke
cargo run --release
```

This replaces the program on the board. The log should look like this, with other numbers:

```text
INFO  Tuftlynx smoke test on the STM32F407 Discovery
INFO  first second skipped: the microphone is starting up
INFO  1: L_Aeq 41.2 dB, L_AFmax 44 dB, L_Cpeak 63.5 dB (indicative), signature ok
INFO     processor: sound 300 ms of each second, signing 10 ms, checking 20 ms
...
INFO  SMOKE TEST PASSED: 10 good seconds in a row
```

| LED | Meaning |
|---|---|
| Green | The last second was good |
| Orange | Loud: `L_AFmax` of 80 dB or more. Clap next to the board to see it |
| Red | The last second failed. The log says why: no valid frame, a silent microphone, or lost sound |

Keep the `processor` line: it says how much of the processor the sound code needs and how long a signature takes, which
the PC can't tell. The sound code stops while a frame is signed, and the board stores 128 ms of microphone data for that.

## Checked so far

The firmware has not run on a board yet. It ran in the Renode emulator with computed microphone bits instead of the
microphone, because Renode doesn't model that interface. So the clock settings, the microphone wiring and the processor
load are open until the first run. The pins come from
[ST's board files](https://github.com/STMicroelectronics/stm32f4discovery-bsp).
