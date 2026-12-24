//! Workshop monitor gateway: verifies frames from the nodes, keeps room state and raises indicative alerts against
//! Polish BHP and EU OSH thresholds. The core ([`core::Gateway`]) has no I/O; [`store`] and [`service`] add disk
//! and MQTT around it.

pub mod alert;
pub mod config;
pub mod core;
mod room;
pub mod service;
pub mod store;
pub mod tls;
pub mod update;
