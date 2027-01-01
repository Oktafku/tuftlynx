# Design

Status: step 1, simulated sensors. This page describes the code as built. Terms: `../GLOSSARY.md`.
Decisions: `adr/`.

## Components

```mermaid
flowchart LR
    subgraph shared["wm-shared (no_std)"]
        FR["frame: Reading, Frame,<br/>encode / decode / sign / verify"]
        TH["thresholds: limit values<br/>with their sources"]
    end
    subgraph node["wm-node"]
        PDM["pdm: microphone bits<br/>to samples"]
        DSP["dsp: A and C weighting,<br/>L_Aeq, L_AFmax, L_Cpeak"]
        NC["Node: readings, buffer,<br/>counter, signing"]
        UP["update: signed image,<br/>anti-rollback"]
        SIM["sim (feature): simulated sensors,<br/>MQTT client"]
    end
    subgraph gw["wm-gateway"]
        CORE["Gateway core (no I/O):<br/>registry, rate limit, verify,<br/>room state, alerts"]
        CFG["config: site TOML"]
        ST["store: frame log,<br/>security events, export, erase"]
        SVC["service: MQTT over TLS in,<br/>alerts out, logs"]
        TLS["tls: TLS 1.3 client,<br/>site CA only"]
        CLI["wm-gateway binary:<br/>run, check-config,<br/>export, erase, check-update"]
        UPD["update: compares with<br/>the published releases"]
    end
    subgraph ev["wm-evidence"]
        REC["record: one value<br/>per requirement"]
        MRG["wm-evidence binary:<br/>put, sbom, osv, merge"]
    end
    BRK["Mosquitto<br/>(deploy/: one TLS listener,<br/>passwords, ACL)"]
    PDM --> DSP
    DSP --> NC --> FR
    SIM --> NC
    SIM -- "wm/frames/node-id" --> BRK
    BRK -- "wm/frames/+" --> SVC
    SVC -- "wm/alerts/room" --> BRK
    CLI --> SVC --> CORE --> TH
    CLI --> UPD -- "HTTPS, on command" --> GH["GitHub releases"]
    SVC --> TLS
    CORE --> FR
    CFG --> CORE
    SVC --> ST
    MRG --> REC
```

| Component | Responsibility | Requirements |
|---|---|---|
| `wm-shared::frame` | Reading and frame types, compact encoding (postcard), Ed25519 sign and verify | WM-SEC-02, WM-SEC-06, WM-SEC-07, WM-PERF-05 |
| `wm-shared::thresholds` | Every limit value as a named constant with its source in the doc comment | WM-ALM-* |
| `wm-node::dsp` | Digital A and C weighting at 48 kHz, one-second levels | WM-FUN-02, WM-FUN-03, WM-FUN-04 |
| `wm-node::pdm` | Microphone bits (PDM, 3.072 MHz) to samples at 48 kHz; sound pressure from the microphone's sensitivity. Not used by the simulator | WM-FUN-02, WM-FUN-03, WM-SEC-06 |
| `wm-node::Node` | Turn sensor input into one reading per second; keep 600 readings while offline; sign frames | WM-FUN-01, WM-FUN-07, WM-SEC-01, WM-PERF-04 |
| `wm-node::update` | Accept only signed, newer firmware images | WM-SEC-05 |
| `wm-node` `sim` feature, `wm-node-sim` binary | Key generation, simulated sensors (normal, loud, cold, stuffy) and an MQTT over TLS client for the PC | WM-SEC-01, WM-SEC-04 |
| `firmware/f407-smoke` | Runs `pdm`, `dsp` and `Node` on an STM32F407 Discovery board and checks each signed frame on the board. A workspace of its own, outside the releases | none: a feasibility check |
| `wm-gateway` core | Rate limit, verify frames, keep room state, raise alerts. No clock or network inside: time is passed in | WM-SEC-01..03, 07..09, 13..15, WM-FUN-05, 08, 09, WM-ALM-* |
| `wm-gateway::config` | Load and validate the site configuration; room IDs must be plain topic levels (`a-z`, `0-9`, `_`, `-`) | WM-FUN-10 |
| `wm-gateway::store` | Append-only frame log, security events, alert log, CSV export with the notice line, erase all. Counts damaged log lines and records them, exports and erases as security events | WM-FUN-06, WM-FUN-09, WM-SEC-08, WM-SEC-10 |
| `wm-gateway::service` | Adapter between the broker and the core: subscribes `wm/frames/+`, hands each frame to the core with its topic, ticks the core every 500 ms, publishes alerts to `wm/alerts/<room>`, keeps its broker session so frames queue while it restarts | WM-SEC-04, WM-SEC-15 |
| `wm-gateway::tls` | TLS 1.3-only client config trusting the site CA alone; aws-lc-rs prefers the hybrid post-quantum key exchange X25519MLKEM768 | WM-SEC-04 |
| `wm-gateway::update` | On command only: read the published releases from GitHub, compare versions, read the "Security update" line of the notes. Installs nothing | WM-VUL-05 |
| `wm-gateway` binary | `run` (password from `WM_BROKER_PASSWORD`, stops on Ctrl-C), `check-config`, `export`, `erase --yes`, `check-update`; opens no listening socket | WM-SEC-10, WM-SEC-11, WM-VUL-05 |
| `wm-evidence` | Tests and CI steps write one measured value per requirement to `target/evidence/<ID>.json`; `sbom` fails if an SBOM leaves out a direct dependency; `osv` counts what OSV lists for the broker without a reason in `deploy/mosquitto-osv.toml` and fails if OSV does not know the package; `merge` builds the Snoutfox results file | WM-VUL-01, WM-VUL-02, WM-VUL-04 |
| `deploy/mosquitto.conf`, `deploy/acl` | Broker with one TLS 1.3 listener, no anonymous access, a password per user and topic access per user (a node writes only `wm/frames/<its id>`); client ID = user name, packets of at most 1 KiB, a byte cap on queued messages, failed logins logged | WM-SEC-04, WM-SEC-11, WM-SEC-12, WM-SEC-16 |

## Seams under test

The `tdd` skill asks to agree the seams before writing tests. The tests sit at these seams; confirming them is open
point D1.

| # | Seam | What tests there catch | What they miss |
|---|---|---|---|
| 1 | `wm_shared::frame` encode, decode, sign, verify | Format size, round trip, tampering, arbitrary bytes (property tests) | Network behaviour |
| 2 | `wm_node::dsp::LevelMeter` (samples in, levels out) | Weighting curves and level arithmetic against the analytic definitions | Real microphone response |
| 3 | `wm_node::Node` (sensor input and link state in, frames out) | One frame per second, buffering, counter, no audio path, state size | Timing on real hardware |
| 4 | `wm_node::update::verify` | Signature and version checks on update images | Flash writing (step 2) |
| 5 | `wm_gateway::Gateway` core (frame bytes and time in, accepted readings, alerts and events out) | All security checks and every alarm rule, deterministically | Broker and disk |
| 6 | `wm_gateway::config::load` | Invalid site configurations are refused | |
| 7 | `wm_gateway::store` | Restart keeps data; damaged lines are counted; exports are recorded; erase removes everything | Disk failures |
| 8 | System (`crates/wm-gateway/tests/system/`): the shipped `deploy/` broker files, the `wm-gateway` binary and simulated nodes | TLS 1.3 only, one listener, topic access, session binding, packet size limit, queue cap, a flood from one node account, failed-login log, end-to-end alarm, latency, throughput and loss with 1000 nodes | Radio links and real hardware (step 2) |
| 9 | `wm_gateway::update::find` (installed version and release list in, answer out) | Version order, skipped security releases, unclear notes, error answers | The connection to GitHub |
| 10 | `wm_node::pdm::PdmDecimator` (microphone bits in, samples out) | Level and frequency response with a computed bit stream, ultrasound folding back, a stuck microphone | The real microphone and its wiring |

Seam 5 is the deep module: most behaviour sits behind one small interface, and it needs no mocks because time and
input are plain values.

## Test strategy

- **TDD**, one vertical slice at a time. Requirement-verifying tests sit in a module named after the requirement ID
  in snake case so Snoutfox links them (`adr/0003-requirement-ids-in-test-names.md`).
- Expected values come from the regulation text or the analytic definitions (A-weighting formula, Pa²·s
  arithmetic), never from the code under test.
- Property-based tests (proptest) on the frame decoder.
- Measured requirements: tests write their value with `wm_evidence::record`; CI adds the SBOM and cargo-deny
  counts with `wm-evidence put` and the broker count with `wm-evidence osv`, merges everything with `wm-evidence merge`
  and runs `snoutfox check` on the results and both JUnit files. The report lands in the job summary and as an
  artifact. A second report also has the requirements for the real device (`requirements/step-2.csv`), and its gaps don't
  fail the job. On a pull request, a comment lists what changed since the last report from `main`; pull requests from
  forks get it in the job summary only.
- System tests start a real Mosquitto 2.x from the shipped `deploy/` files, changing only the file directory and the
  port, with a throwaway CA made by rcgen. They need `mosquitto`, `mosquitto_passwd` and `openssl` on the machine.
- Load tests (seam 8, names under `load::`, nextest profile `load`) run 1000 nodes for 60 s twice, on the release
  build, in their own CI job. Every frame flips its room's maximum-level alarm, so the alert stream gives latency
  and throughput. Latency is taken at an alert reader, one broker hop after the gateway publishes: an upper bound.

## Data flow

1. The node samples sensors; the microphone is read at 48 kHz and reduced to levels every second. Samples are dropped
   after each block.
2. Each second the node builds a reading, stores it in a 600-slot ring buffer and, when the link is up, sends the
   oldest buffered readings as signed frames (QoS 1) to `wm/frames/<node-id>`. The broker lets a node write only to
   its own topic.
3. The gateway checks: at most 10 frames per second on the node's topic after a burst of up to 100, node ID matches the
   topic, known node, valid signature, reading time and counter at most 10 s ahead of the gateway clock, counter higher
   than the last one. The rate limit comes first, so few frames of a flood reach the slow signature check. Rejected
   frames become security events, at most one per kind and node each second; a repeated delivery of the last frame is
   dropped quietly. A node whose counter an attacker pushed ahead recovers when it restarts, because the simulator seeds
   its counter from the clock.
4. Accepted readings update the room state (exposure sum, 5-minute, 15-minute and 8-hour averages) and are appended
   to the frame log.
5. When a rule changes state, the gateway publishes an alert to `wm/alerts/<room>` (`wm/alerts/<room a>|<room b>`
   for the illuminance ratio between adjacent rooms) and logs it. Every alert carries the "indicative, not an
   accredited measurement" notice.
6. Every 500 ms the gateway checks for nodes silent for 5 s (node-offline alert) and flushes its logs.
