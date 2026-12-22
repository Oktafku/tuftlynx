# Security policy

This is a proof of concept, not a product on the market. Reports are still welcome.

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting on this repository
(**Security** tab, **Report a vulnerability**), or email info@bugzapper-testing.com. Include what you found, how to
reproduce it, and the commit or release you tested.

## What happens next

- We aim to send an acknowledgement within 5 working days.
- We aim to confirm or reject the finding, tell you when we expect a fix if we plan one, and keep you posted.
- When we release a fix, we intend to publish an advisory describing the vulnerability, its impact and the fix, and
  credit you unless you prefer otherwise.

## Supported versions

Fixes go into `main` and the next release. Older releases are not patched, and no support period is promised while this
is a proof of concept.

## Scope

The code in this repository: node core and simulator, gateway, shipped broker configuration and CI. Third-party
components, the Mosquitto broker included, are tracked through the SBOMs that CI produces; please report their bugs upstream too.
