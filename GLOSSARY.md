# Glossary

Domain terms for the workshop monitor. Implementation details belong in `docs/design.md`, not here.

**BHP**: *bezpieczeństwo i higiena pracy*, Polish occupational health and safety law and practice. _Avoid_: OSH when
the Polish rules are meant.

**OSH**: occupational safety and health, used for the EU rules (for example Directive 2003/10/EC).

**Indicative reading**: a value the monitor computes for a room, continuously, to show trends and early warnings. It
is not a measurement in the legal sense. _Avoid_: measurement, compliance check.

**Accredited measurement**: the official measurement of a harmful agent, made by an accredited laboratory, that
represents a worker's personal exposure. The monitor never replaces it.

**NDS**: *najwyższe dopuszczalne stężenie*, the Polish 8-hour time-weighted exposure limit for a substance (here CO2).

**NDSCh**: *najwyższe dopuszczalne stężenie chwilowe*, the Polish 15-minute short-term exposure limit.

**NDN**: *najwyższe dopuszczalne natężenie*, the Polish limit for a physical agent (here noise).

**Daily noise exposure (E_A)**: the A-weighted sound energy a room receives from shift start, in Pa²·s. 3.64 x 10^3
Pa²·s equals L_EX,8h 85 dB.

**L_EX,8h**: the daily noise exposure level, the A-weighted level that over 8 hours would give the same E_A.

**L_Aeq**: equivalent continuous A-weighted sound level over an interval (one second on the node).

**L_AFmax**: highest A-weighted sound level with time weighting F (fast, 125 ms) in an interval.

**L_Cpeak**: highest C-weighted instantaneous sound pressure level in an interval.

**PDM**: pulse-density modulation, the stream of single bits a digital microphone sends. The share of ones follows the
sound pressure.

**Room**: a monitored space with one work type and one or more nodes. Thresholds apply per room.

**Work type**: what a room is used for, which sets its minimum temperature: light physical work and offices (18 °C)
or other work rooms (14 °C).

**Heavy physical work**: a room setting for work that uses more than 1500 kcal per shift for men or 1000 kcal for
women (§ 30a ust. 3). It lowers the heat warning from 28 °C to 25 °C.

**Node**: a sensor device in a room. It reduces raw sensor data to readings and sends signed frames.

**Reading**: one second of a node's values: temperature, humidity, L_Aeq, L_AFmax, L_Cpeak, CO2, illuminance.

**Frame**: a reading plus node ID, counter and signature, as sent over the network.

**Gateway**: the Linux service that verifies frames, keeps room state and raises alerts.

**Broker**: the MQTT server that carries frames and alerts between nodes and the gateway.

**Device registry**: the gateway's list of nodes it accepts, with each node's public key and room.

**Site configuration**: `site.toml` in the gateway's data directory: broker settings, rooms and the device registry.

**Site CA**: the certificate authority whose certificate the nodes and the gateway trust for the broker's TLS
certificate, and nothing else.

**Alert reader**: any client that subscribes to `wm/alerts/#`, for example a dashboard, as a broker user that can read
alerts and nothing else (`wm-monitor`). The broker uses the user name as the client ID, so each reader needs its own
user.

**Alert**: anything the gateway raises for people. Three kinds:
- **Alarm**: an indicative reading reaches the value of a legal limit (NDN, NDS, NDSCh), the minimum temperature or
  the 35 °C cap. It is not a finding that the limit is exceeded.
- **Warning**: an action value is reached before the limit: the EU noise action value, or the § 30a heat threshold
  above which the employer must act.
- **Advisory**: a guideline or operator-set value is crossed, or a re-measurement looks due. Never a legal limit.

**Security event**: a record of security-relevant activity at the gateway (unknown node, bad signature, replay, rate
limit, configuration loaded, data erased, data exported, damaged log lines).
