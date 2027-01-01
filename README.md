<h1 align="center">Tuftlynx</h1>

<p align="center"><b>Indicative continuous monitoring between accredited-lab measurements.</b></p>

<p align="center">
  <sub>powered by</sub><br>
  <a href="https://www.bugzapper-testing.com/"><img src="docs/assets/bugzapper-lockup-tile.svg" height="40" alt="Bug Zapper"></a>
</p>

Proof of concept of a workshop environment monitor. Sensor nodes read temperature, humidity, noise
level, CO2 and lighting; a gateway collects the readings and raises alarms against Polish occupational health and
safety (BHP) and EU thresholds.

**Status: step 1, simulated sensors. Not for production use.**

**What it is not.** The readings are *indicative*: continuous monitoring between the official measurements, which in
Poland are made by accredited laboratories and represent personal exposure. The monitor never assesses BHP
compliance and never replaces those measurements. It is not a safety system: nobody's protection may depend on an
alert arriving. Before sensors go into a real workplace, check whether staff must be told about them (open point L8
in [`docs/open-points.md`](docs/open-points.md)).

It is also the demo project for [Snoutfox](https://github.com/Oktafku/snoutfox): every requirement has a written
reason, and every CI run leaves requirement-traced evidence.

## How it fits together

```mermaid
flowchart LR
    subgraph N["Node (no_std core, simulated on a PC in step 1)"]
        S["Sensors:<br/>temperature, humidity,<br/>microphone, CO2, light"] --> D["On-node processing:<br/>A/C weighting, levels in dB<br/>(audio never leaves the node)"]
        D --> F["Signed frame, 1 per second<br/>(Ed25519, counter)"]
    end
    F -- "MQTT over TLS 1.3" --> B["Broker<br/>(Mosquitto, TLS listener only)"]
    B --> V
    subgraph G["Gateway (Linux)"]
        V["Verify: rate limit, topic,<br/>known node, signature,<br/>clock, counter"] --> A["Room state:<br/>exposure sum, averages"]
        A --> R["Alarms and advisories<br/>(indicative)"]
        V --> L["Frame log and<br/>security events"]
    end
    Sh["Shared crate:<br/>frame format, units,<br/>thresholds"] -.-> N
    Sh -.-> G
```

Rust crates in one workspace: `wm-shared` (frame format, units, thresholds), `wm-node` (a `no_std` core so step 2 can
run on a microcontroller, with a PC simulator around it), `wm-gateway`, and `wm-evidence` (collects measured values
for Snoutfox). The MQTT broker is Mosquitto, run next to the gateway with the configuration shipped in
[`deploy/`](deploy/). Design and decisions: [`docs/design.md`](docs/design.md) and [`docs/adr/`](docs/adr/).

## Run it

Needs Rust (the toolchain in `rust-toolchain.toml` installs itself), Mosquitto 2.x and OpenSSL. Step-by-step set-up
of a broker, a gateway and simulated nodes on one Linux machine: [`deploy/README.md`](deploy/README.md). Intended use,
known risks, updates (`wm-gateway check-update`) and erasing: [`docs/user-information.md`](docs/user-information.md).

```bash
cargo run -p wm-node --features sim --bin wm-node-sim -- keygen --out node-1.key
cargo run -p wm-gateway -- --data-dir var check-config
WM_BROKER_PASSWORD=... cargo run -p wm-gateway -- --data-dir var run
WM_BROKER_PASSWORD=... cargo run -p wm-node --features sim --bin wm-node-sim -- \
  run --id 1 --key-file node-1.key --broker localhost:8883 --ca var/ca.pem --scenario loud
```

Quality gates, the same as CI (tool installs: `cargo install cargo-nextest cargo-deny cargo-cyclonedx`):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build -p wm-node --lib --target thumbv7em-none-eabihf   # no_std core
cargo nextest run --workspace --profile ci                    # unit and system tests, JUnit in target/nextest/ci/
cargo nextest run -p wm-gateway --profile load --cargo-profile release   # 1000 nodes, 2 x 60 s
cargo deny check
```

## Requirements and evidence

[`requirements/requirements.csv`](requirements/requirements.csv) holds 49 requirements in four groups, each with its
reason and source:

| Group | IDs | Source |
|---|---|---|
| Security | `WM-SEC-*`, `WM-VUL-*` | Cyber Resilience Act, Annex I Parts I and II |
| Device function | `WM-FUN-*` | Thresholds' needs; IEC 61672-1 weighting curves (cited by number) |
| Alarm thresholds | `WM-ALM-*` | Dz.U. 2018 poz. 1286, Dz.U. 1997 nr 129 poz. 844, Dz.U. 2011 nr 33 poz. 166, Dz.U. 2005 nr 157 poz. 1318, Directive 2003/10/EC |
| Speed and scale | `WM-PERF-*` | Measured design targets (latency, throughput, frame loss, node memory, frame size) |

Three more are for the real device of step 2, which does not exist yet:
[`requirements/step-2.csv`](requirements/step-2.csv). They are in a second report, so they don't fail CI.

How to read the file: [`requirements/README.md`](requirements/README.md). The clause packs in [`packs/`](packs/) map
requirements to paragraphs of the Polish and EU texts. **Clause mappings are informative, not legal advice.** The Cyber
Resilience Act is used as a source of security requirements: this proof of concept is not placed on the market and
claims no CRA conformity.

CI judges every requirement on every run: the `evidence` job merges the measured values, runs `snoutfox check` on
them and both JUnit files, and puts the report in the job summary. On a pull request it also
comments what changed since the last report from `main`. To check only the requirements file:

```bash
uvx snoutfox@1.1.0 validate --requirements requirements/requirements.csv \
  --pack cra --pack packs/pl-ndn.toml --pack packs/pl-bhp.toml \
  --pack packs/pl-pomiary.toml --pack packs/pl-halas.toml --pack packs/eu-noise.toml
```

## Repository map

| Path | What |
|---|---|
| `crates/` | `wm-shared`, `wm-node`, `wm-gateway` (system and load tests in `tests/system/`), `wm-evidence` |
| `firmware/f407-smoke/` | Smoke test of the node core on an STM32F407 Discovery board; not the node of step 2 |
| `deploy/` | Mosquitto configuration, ACL and set-up steps; `mosquitto-osv.toml` says why the OSV entries for the tested broker package don't affect this set-up |
| `requirements/` | Requirements (Snoutfox CSV format) and how to read them |
| `packs/` | Clause packs for the Polish and EU OSH texts (the CRA pack comes from Snoutfox) |
| `docs/user-information.md` | For operators: intended use, risks, set-up, updates, erasing, contacts |
| `docs/releasing.md` | For the maintainer: release steps and the advisory template |
| `docs/design.md` | Components, seams under test, test strategy |
| `docs/adr/` | Architecture decision records |
| `docs/threat-model.md` | Cybersecurity risk assessment that the security requirements come from |
| `docs/open-points.md` | Open, parked and answered design questions |
| `docs/assets/` | Bug Zapper logo used in this README |
| `GLOSSARY.md` | Domain terms (BHP, NDN, L_EX,8h, frame, node...) |
| `LICENSE`, `NOTICE` | Apache-2.0 licence text and copyright notice |
| `deny.toml`, `clippy.toml`, `.config/nextest.toml` | Supply-chain policy, lint settings, test profiles (`ci`, `load`) |
| `.claude/skills/` | Agent skills used in this repo, with pinned sources |

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Security issues: [`SECURITY.md`](SECURITY.md).

## Licence

Maintained by Bug Zapper. Apache License 2.0: [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE). Vendored skills in
`.claude/skills/` keep their own MIT licences ([`.claude/skills/SOURCES.md`](.claude/skills/SOURCES.md)).
