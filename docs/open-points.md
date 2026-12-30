# Open points

Questions the code can't answer. Each has a default the work currently follows, so nothing is blocked. Answer by
number; resolved points move into the requirements, an ADR or the code, and are logged under Answered.

## Parked until step 2 (real device)

| # | Question | Default until answered |
|---|---|---|
| L8 | Does a noise-level sensor in a workshop count as employee monitoring under the Labour Code, needing notice to staff? Worth a legal review before any host trial | Levels only, no audio (WM-SEC-06); question parked until step 2 |
| D4 | Node authentication in step 2: TLS client certificates per node on top of frame signatures? | Frame signatures only in step 1 (ADR 0002) |
| D8 | Add a requirement that no frame is lost across a gateway restart of up to 60 s? The broker now queues frames for the gateway's session (60 000 messages), the per-node limit lets one minute of backlog through, and a test covers that for one node, but the full load of 1000 nodes across a restart is not tested | Parked (2026-12-19): a good design choice, but the monitor is not a safety-critical device |
| D14 | Per-node publish rate limit at the broker: a node account can fill the gateway's shared queue while the gateway is stopped (accepted for step 1, see the threat model, residual risk). A broker plugin that limits each client, or one gateway session per room group? | The gateway's per-node limit only (WM-SEC-09, WM-SEC-14) |
| D11 | The simulator starts each node's counter at the Unix time in ms, so a restarted simulator never repeats a counter. A real node in step 2 needs a counter kept in flash (and an ADR) | As built |

## Answered (2026-12-19 to 2026-12-30)

- **L3:** time weighting F for L_Amax (WM-ALM-03 rationale).
- **L5:** 1000 ppm comes from the German Environment Agency's indoor-air guide values for CO2 (WM-ALM-06,
  `requirements/README.md`).
- **L6:** half the NDN means half the daily exposure in Pa²·s; confirm with an accredited lab (WM-ALM-11).
- **L7:** the Polish transposition, Dz.U. 2005 nr 157 poz. 1318, is the `pl-halas` pack (WM-ALM-01, -02, -04).
- **D6:** Apache-2.0 (`LICENSE`, `NOTICE`, crate manifests).
- **D7:** the project is named Tuftlynx (2026-12-21). Crate names (`wm-*`) and requirement IDs (`WM-*`) stay as they are.
- **D10:** keep the rustls-webpki advisory ignores until rumqttc moves to 0.103 (`deny.toml`).
- **D15:** what OSV lists for the broker package may stay when a written reason shows that it does not affect this set-up
  (`deploy/mosquitto-osv.toml`, WM-VUL-04). A new package version needs new reasons.
- **D1, D2, D3, D5, D9, D12, D13, P2:** as listed in `docs/design.md`, `requirements.csv`, `SECURITY.md`, the code,
  CI and `.claude/skills/SOURCES.md`.

## Noticed, not changed

- The TLS client set-up exists twice, in `wm-gateway::tls` and in the `wm-node-sim` binary (`wm-node` must not depend
  on the gateway). It could move to `wm-shared` behind a `std` feature.
- `wm-node-sim --help` shows the backticks around `L_AFmax` from the doc comment that clippy asks for.
