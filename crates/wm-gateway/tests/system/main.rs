//! System tests: the shipped broker configuration (`deploy/`), the `wm-gateway` binary and the node simulator run
//! together on one machine. Tests under `load::` are the performance runs (nextest profile `load`).

mod broker;
mod e2e;
mod flood;
mod load;
mod restart;
mod support;
