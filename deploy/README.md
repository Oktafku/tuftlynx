# Deploying step 1 on one Linux machine

Indicative monitoring only: readings are not accredited measurements.

1. **Certificates.** Make a site CA and a server certificate for the broker's host name (`server.pem`,
   `server.key`, `ca.pem`). Any tool works; the tests use rcgen. Keep the CA key offline.
2. **Broker.** Install Mosquitto 2.x and copy `mosquitto.conf` to `/etc/mosquitto/conf.d/wm.conf`. Put the other
   files directly in `/etc/mosquitto/`: `acl` as `wm-acl`, the certificates as `wm-ca.pem`, `wm-server.pem` and
   `wm-server.key`, and a password file `wm-passwd`. Ubuntu 26.04 confines Mosquitto with an AppArmor profile that
   reads only from there (and `conf.d/`, `certs/`, `ca_certificates/`); a subfolder such as `/etc/mosquitto/wm/`
   fails with "Unable to open". Create the password file with
   `mosquitto_passwd -c /etc/mosquitto/wm-passwd wm-gateway` and add one user per node, named by node ID, plus
   `wm-monitor` for anything that reads alerts. The broker uses each user name as the client ID, so a second alert
   reader needs a user of its own, with the same `topic read wm/alerts/#` line in `wm-acl`. Failed logins appear in
   the broker log as "not authorised"; if the port is reachable from an untrusted network, feed them to an attempt
   limiter such as fail2ban. Make the files owned by the `mosquitto` user and set mode 600 on
   `wm-server.key`, `wm-passwd` and `wm-acl`: Mosquitto started as root drops to that user before reading them, and 2.0.18
   warns about world-readable password and ACL files (later versions refuse them).
3. **Nodes.** For each node run `wm-node-sim keygen --out node-<id>.key`; it prints the public key for the registry.
   Keys are generated from the operating system's random source, one per node, never shared.
4. **Gateway.** Write `var/site.toml` (rooms, nodes with public keys, broker host, CA file) and copy `ca.pem` next
   to it. Check it with `wm-gateway check-config`, then `WM_BROKER_PASSWORD=... wm-gateway run`.
5. **Simulated node.** `WM_BROKER_PASSWORD=... wm-node-sim run --id 1 --key-file node-1.key --broker <host>:8883
   --ca ca.pem --scenario loud`.

Erase everything before a gateway moves site: `wm-gateway erase --yes`.
