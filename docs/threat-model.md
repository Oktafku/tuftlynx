# Threat model

Cybersecurity risk assessment for step 1 (CRA Art. 13(2); the technical file asks for it in Annex VII point 3). It is
the source of the `WM-SEC-*` and `WM-VUL-*` requirements. Method: assets, entry points, then STRIDE per entry point.
Informative, not legal advice. Review it when step 2 adds real hardware and radio.

## Intended purpose and use

Indicative, continuous monitoring of temperature, humidity, noise level, CO2 and lighting in workshop rooms, with
alerts against Polish BHP and EU OSH thresholds. Operated by the workshop on its own network. Not a safety system:
nobody's protection may depend on an alert arriving, and official measurements stay with accredited labs.

## Assets

| Asset | Why it matters |
|---|---|
| Readings and alerts | Wrong values could hide a hazard or cause false alarms |
| Node signing keys | Whoever holds one can send readings as that node |
| Firmware update key | Whoever holds it can run code on every node |
| Device registry and site configuration | Decide which nodes count and which thresholds apply |
| Privacy of people in the room | A microphone in a workplace could be used to listen in |
| Gateway availability | No gateway, no monitoring |

## Entry points

1. MQTT broker listener (network).
2. Frames arriving at the gateway (through the broker).
3. Firmware update images arriving at a node.
4. Site configuration file and gateway commands (local operator).
5. Third-party crates and the build pipeline.
6. The answer of the update check, and downloaded releases.

## Threats and mitigations

| # | Entry | STRIDE | Threat | Mitigation | Requirement |
|---|---|---|---|---|---|
| T1 | 2 | Spoofing | Fake node sends readings | Device registry; per-node Ed25519 key, no shared or default key | WM-SEC-01, WM-SEC-02 |
| T2 | 2 | Tampering | Reading altered on the way (broker, network) | Signature over the whole reading | WM-SEC-02 |
| T3 | 2 | Tampering | Old quiet readings replayed during a loud shift | Per-node counter must increase | WM-SEC-03 |
| T4 | 1 | Information disclosure | Readings sniffed on the network | TLS 1.3, no plaintext listener | WM-SEC-04 |
| T5 | 1 | Elevation, DoS | Extra open ports widen the attack surface | One TLS listener; gateway opens none | WM-SEC-11 |
| T6 | 2 | Denial of service | Malformed or oversized frames crash or stall the gateway | Bounded decoder, property-tested; broker refuses packets over 1 KiB and caps queued bytes | WM-SEC-07, WM-SEC-12, WM-SEC-16 |
| T7 | 2 | Denial of service | One node floods the gateway | Per-node rate limit, applied before the signature check; at most one security event per kind, node and second (residual risk below) | WM-SEC-09, WM-SEC-14 |
| T8 | 3 | Tampering, elevation | Malicious or old firmware installed | Signed images, version must increase | WM-SEC-05 |
| T9 | node | Information disclosure | Microphone used to listen to people | Levels only; frame format has no audio field and is at most 128 bytes | WM-SEC-06, WM-PERF-05 |
| T10 | 2, 4 | Repudiation | Attacks go unnoticed or are blamed on another node | Security event log, on by default; events recorded under the topic's node; failed broker logins logged | WM-SEC-08, WM-SEC-12, WM-SEC-15 |
| T11 | 4 | Information disclosure | Readings copied out unnoticed, or left on a gateway that moves site | Exports recorded; erase-all command; steps for the broker files (`deploy/README.md`) | WM-SEC-08, WM-SEC-10 |
| T12 | 5 | Tampering | Vulnerable or malicious dependency | cargo-deny and an OSV check of the broker on every change and weekly, with a written reason for every exception (`deny.toml`, `deploy/mosquitto-osv.toml`); SBOMs | WM-VUL-01, WM-VUL-02, WM-VUL-04 |
| T13 | all | (process) | Vulnerability reported but not handled | Coordinated disclosure policy | WM-VUL-03 |
| T14 | 1 | Spoofing, DoS | A node account takes over the gateway's or another node's broker session | Broker uses the user name as client ID | WM-SEC-12 |
| T15 | 2 | Tampering, DoS | A reading dated in the future freezes a room's state, or a huge counter locks a node out | Reading time and counter bounded by the gateway clock, also when state is rebuilt | WM-SEC-13 |
| T16 | 1, 2 | Elevation, information disclosure | A taken-over node account or a memory bug is used to reach further | A node account reads no topic; capped broker queue; no `unsafe` in our code | WM-SEC-16 |
| T17 | 6 | Tampering, spoofing | A false answer hides an update, or an altered program is passed off as a release | HTTPS to GitHub; the check installs nothing and says when it got no answer; signed build provenance to check a download against (`docs/user-information.md`). Whoever controls the GitHub repository can still publish a bad release | WM-VUL-05 |

## Residual risk

**One node account can still cost other nodes' readings while the gateway is stopped or restarting** (`open-points.md`,
D14). All nodes share one broker queue of 60 000 messages, and Mosquitto has no publish rate limit per client. A node
account that floods the queue while nobody empties it can fill it within seconds, and the broker then drops new frames,
also other nodes'. Those readings are lost. While the gateway runs, its limit per node acts before the signature check,
and a test shows that a 20-second flood of forged frames from one account cost another node no
reading (WM-SEC-09).

We judge what is left as exploitable by someone who holds a node's password and can reach the broker. The impact is
limited to lost readings: a node's password alone does not get a forged reading accepted. The loss is easy to miss.
After a restart there may be no node-offline alert for the other nodes; what shows is a gap in the frame log and, if the
security log is on, rate-limit events for the flooding account. We accept it for step 1, where sensors are simulated and
nobody's protection may depend on the readings. We do not accept it for real sensors in a workplace: step 2 has to limit
each node at the broker, with a plugin or with separate gateway sessions.

On 2026-12-22 the maintainer chose to fix the flood on a running gateway first and to accept the rest for step 1. To be
looked at again when step 2 starts, or when someone reports a worse effect.

## Out of scope for step 1

Physical attacks on nodes (key extraction from flash), radio jamming, secure boot and key provisioning in the factory.
They come with real hardware in step 2. Accepted for step 1: the simulator stores node keys in files on the PC.
