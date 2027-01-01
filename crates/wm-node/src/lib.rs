//! Workshop monitor node. The core (`dsp`, `pdm`, `Node`, `update`) is `no_std` and heap-free so step 2 can run it on a
//! microcontroller. The `sim` feature adds the PC simulator around it.
#![cfg_attr(not(any(test, feature = "sim")), no_std)]

pub mod dsp;
mod node;
pub mod pdm;
pub mod update;

pub use node::{BUFFER_READINGS, EnvSample, Link, MAX_FRAMES_PER_SECOND, Node};

#[cfg(feature = "sim")]
pub mod sim;
