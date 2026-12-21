# Rust workspace with a no_std node core

The monitor is one Cargo workspace of three crates: `wm-shared` (frame format and thresholds, `no_std`), `wm-node`
(a `no_std`, heap-free core plus a PC simulator behind the `sim` feature) and `wm-gateway` (Linux, std, tokio). The
node core is `no_std` from day one so step 2 can run the same code on a microcontroller, and so the node's memory
budget (WM-PERF-04) is a property of the code that tests can check on the PC. Rust was chosen
(2026-12-18) for memory safety without a garbage collector on both ends; Snoutfox itself stays Python.

## Considered options

- **C on the node, Rust or Go on the gateway**: two languages and no shared frame code; the frame format would be
  written twice. Dropped.
- **std on the node, port later**: faster start, but the port is where memory and allocation surprises appear.
  Dropped.
