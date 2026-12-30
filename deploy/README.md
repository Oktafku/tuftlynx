# Deploying step 1 on one Linux machine

Indicative monitoring only: readings are not accredited measurements.

1. **Certificates.** Make a site CA and a server certificate for the broker's host name (`server.pem`,
   `server.key`, `ca.pem`). Any tool works; the tests use rcgen. Keep the CA key offline.
2. **Broker.** Install Mosquitto 2.0.21 or later, or a distribution package with the later security fixes backported.
   Versions up to 2.0.18 have a memory flaw that crafted packets can trigger (CVE-2024-8376), and 2.0.21 fixes a leak
   that a logged-in client can cause. Ubuntu 26.04 ships 2.0.22; the 2.0.18 in Ubuntu 24.04 is affected. `mosquitto -h`
   shows the version. The OSV database has newer entries for the package in Ubuntu 26.04; `mosquitto-osv.toml` says for
   each why it does not affect this set-up with that package. Don't add a WebSocket listener to 2.1.0, 2.1.1 or 2.1.2:
   anyone who can reach it can crash the broker (CVE-2026-110486). Copy `mosquitto.conf` to
   `/etc/mosquitto/conf.d/wm.conf`. Put the other files directly in `/etc/mosquitto/`: `acl` as `wm-acl`, the
   certificates as `wm-ca.pem`, `wm-server.pem` and `wm-server.key`, and a password file `wm-passwd`. Ubuntu 26.04
   confines Mosquitto with an AppArmor profile that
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

Run the gateway as a user of its own, not as root, and let only that user read its data directory.

## Taking it out of service, or moving it to another site

1. Stop the gateway and run `wm-gateway --data-dir var erase --yes`. It deletes the readings, logs, settings, device
   registry and CA file, and leaves one event that says so.
2. Stop the broker and delete its files. Messages it still held go with it, because the shipped configuration keeps
   them in memory only.

   ```bash
   sudo systemctl stop mosquitto
   sudo rm /etc/mosquitto/conf.d/wm.conf /etc/mosquitto/wm-{acl,passwd,ca.pem,server.pem,server.key}
   ```

3. Delete each node's key file (`node-<id>.key`) and any copy of `ca.pem`. If the site CA is no longer used, destroy
   its key too.
4. Delete CSV exports you no longer need, and clear the broker's log: it holds user names, IP addresses and times.

These steps delete files, they don't overwrite them, so someone with the disk may recover the contents. Keep the data
on an encrypted disk, or wipe or destroy the disk when the machine leaves your hands.
