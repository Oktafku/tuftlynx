# Security policy

This is a proof of concept, not a product on the market. Reports are still welcome.

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting on this repository
(**Security** tab, **Report a vulnerability**). Include what you found, how to reproduce it, and the commit or
release you tested.

## What happens next

- We aim to send an acknowledgement within 5 working days.
- We confirm or reject the finding, agree a fix date with you, and keep you posted.
- Once a fix is released we publish an advisory describing the vulnerability, its impact and the fix, and credit you
  unless you prefer otherwise.

## Scope

The code in this repository: node core and simulator, gateway, shipped broker configuration and CI. Third-party
components are tracked through the SBOM that CI produces; please report their bugs upstream too.
