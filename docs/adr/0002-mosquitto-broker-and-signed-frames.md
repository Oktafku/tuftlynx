# Mosquitto as broker, TLS on the link, Ed25519 signature on every frame

Nodes publish to an Eclipse Mosquitto broker that runs next to the gateway with one TLS 1.3 listener and no plaintext
port (`deploy/mosquitto.conf`). The gateway is an MQTT client (rumqttc with rustls). On top of TLS, every frame
carries a per-node counter and an Ed25519 signature made with the node's own key, and the gateway checks it against
its device registry. TLS protects the link; the signature protects the reading end to end, so a compromised broker
or a misconfigured listener cannot inject or replay readings (WM-SEC-02, WM-SEC-03). Frames are encoded with postcard
(`no_std`, compact) and stay under 128 bytes (WM-PERF-05).

## Considered options

- **Broker embedded in the gateway (rumqttd)**: one binary, but its last release is from 2025 and it brings an HTTP
  metrics server and older TLS crates. A separately maintained, widely deployed broker is the safer CRA choice.
- **TLS client certificates instead of frame signatures**: authenticates the connection, not the reading, and ends
  at the broker. Kept as an option for step 2 (open point), not as a replacement.
- **HMAC with per-node keys**: cheaper, but the gateway would hold every node's secret, so a gateway breach would let
  an attacker forge any node. Ed25519 lets the gateway hold public keys only.

## Consequences

- The broker adds its own access control on top: no anonymous access, a password per user, and an ACL so a node
  can write only `wm/frames/<its id>`. Defence in depth; the frame signature still decides what the gateway accepts.
- The gateway keeps its broker session (clean session off), so QoS 1 frames queue at the broker while it restarts.
  The shipped configuration keeps up to 60 000 queued messages, 60 s at design load, instead of the default 1000.
- TLS is rustls 0.23 with the aws-lc-rs provider, TLS 1.3 only. It offers the hybrid post-quantum key exchange
  X25519MLKEM768 first; a broker whose TLS library has no ML-KEM (OpenSSL before 3.5, as on Ubuntu 24.04) picks
  X25519.
- rumqttc 0.25.1, the latest release, still depends on rustls-webpki 0.102 for one error type. Five RustSec advisories
  on that version are ignored in `deny.toml` with that reason; certificate checks run on rustls-webpki 0.103.
