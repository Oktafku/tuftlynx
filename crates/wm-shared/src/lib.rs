//! Types shared by the workshop monitor node and gateway: the signed frame format and the threshold values with
//! their legal sources. `no_std`, no heap, so the node can use it on a microcontroller.
#![cfg_attr(not(test), no_std)]

pub mod frame;
pub mod thresholds;

pub use ed25519_dalek::{SigningKey, VerifyingKey};
