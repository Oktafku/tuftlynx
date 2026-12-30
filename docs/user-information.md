# Information for operators

What to know before you run Tuftlynx, in the order of the user information list in the Cyber Resilience Act (Regulation
(EU) 2024/2847, Annex II). Informative, not legal advice: this proof of concept is not placed on the market and claims
no CRA conformity.

## Who makes it, and how to reach us

Bug Zapper, https://www.bugzapper-testing.com/, info@bugzapper-testing.com. To report a vulnerability, follow
[`SECURITY.md`](../SECURITY.md).

## Which version you have

Tuftlynx, step 1 (simulated sensors). `wm-gateway --version` shows the version. Between releases the commit identifies
it: `git rev-parse --short HEAD` in the folder you built from.

## What it is for

Indicative, continuous monitoring of temperature, humidity, noise level, CO2 and lighting in workshop rooms, between
the official measurements by accredited laboratories. One workshop runs it on its own network, with the broker and the
gateway on one Linux machine.

It is not for production use and not a safety system. Nobody's protection may depend on an alert arriving.

What protects it: TLS 1.3 to the broker, a signature by each node on every frame, topic access per user, a log of
security events, and no path for audio. The full list with reasons is in
[`requirements/requirements.csv`](../requirements/requirements.csv), the assessment behind it in
[`threat-model.md`](threat-model.md).

## Uses and situations that raise the risk

- **The broker port is reachable from the internet or an office network.** Keep it on a network of its own and limit
  login attempts ([`deploy/README.md`](../deploy/README.md)).
- **Someone relies on the alerts for safety.** While the gateway is stopped or restarting, a flood from one
  node account can make the broker drop other nodes' frames (threat model, residual risk).
- **The gateway is stopped for more than about a minute.** Some readings from that time can be lost, even without an
  attack.
- **A copied node key or password.** Whoever has both can send readings as that node. Replace them if in doubt.
- **An old broker.** Versions up to 2.0.18 have a known memory flaw; the set-up steps say which to use. What the OSV
  database lists for the version we test with, and why we judge that it does not affect this set-up, is in
  [`deploy/mosquitto-osv.toml`](../deploy/mosquitto-osv.toml).
- **Someone can reach the machine itself.** Readings, keys and settings are stored unencrypted.

## Support and updates

No support period is promised while this is a proof of concept. Fixes go into `main` and the next release; older
releases are not patched. Nothing updates itself.

To hear about updates, do at least one of these:

- Run `wm-gateway check-update`, for example once a day from a timer. It says whether a newer release exists and
  whether the release notes state a security fix. Exit code 0 means none, 3 means there is one, 1 means it got no
  answer. It asks GitHub over the internet, so GitHub sees your IP address and the name of this program; it does not
  send your version or anything about your site. The running gateway never does this by itself. If its network has no
  internet access, run the same version of the program on another computer.
- On the GitHub repository choose **Watch**, **Custom**, and tick releases and security alerts. GitHub then notifies
  you.

To update:

1. Download `tuftlynx-<version>-x86_64-linux.tar.gz` from the
   [releases](https://github.com/Oktafku/tuftlynx/releases). It needs Linux with glibc 2.39 or later, such as Ubuntu
   24.04. On other machines, build the release tag from source.
2. Check that our CI built it from this repository, with the [GitHub CLI](https://cli.github.com/):
   `gh attestation verify tuftlynx-<version>-x86_64-linux.tar.gz --repo Oktafku/tuftlynx`. Don't use the file if this
   fails.
3. Read the release notes. Then stop the gateway, replace the programs, run `wm-gateway check-config` and start it
   again.

Your data directory stays as it is. Update Mosquitto through your distribution, separately.

## Setting it up safely

Follow [`deploy/README.md`](../deploy/README.md) and use the shipped `mosquitto.conf` and `acl`. They start with one TLS
port, no anonymous access and no default passwords.

## Changes that affect the security of your data

- Adding a broker user or a line in `wm-acl` lets that user read or send more.
- Adding a node to `site.toml` makes the gateway trust whoever holds that node's key.
- `security_log = false` in `site.toml` stops the record of rejected frames, exports and damaged log lines.
- A CSV export is a plain copy outside the gateway's control. The gateway records that it was made, not where it went.
- Another listener, plugin or bridge in Mosquitto is outside what the tests cover, and the reasons in
  `deploy/mosquitto-osv.toml` don't hold for it.

## Removing it and your data

[`deploy/README.md`](../deploy/README.md) lists the steps for the gateway, the broker and the node keys, and what
deleting does not cover.

## What it is built from

Every CI run produces CycloneDX SBOMs for the gateway, the node simulator and the Mosquitto package the tests ran
against, in the `evidence-inputs` artifact of the [CI run](https://github.com/Oktafku/tuftlynx/actions/workflows/ci.yml).
When a release is published, they are attached to it.
