# Security review with Cloudflare's security-audit skill

Before the repo goes public, and at each step end, run Cloudflare's `security-audit` skill on it
(cloudflare/security-audit-skill, pinned at commit `ff8913c`). Upstream asks for the auditing agent to start
**outside** the audited repository, in a disposable container, with the repository mounted read-only. That is why
the skill is not vendored into `.claude/skills/`.

## Steps

```bash
git clone https://github.com/cloudflare/security-audit-skill.git ~/src/security-audit-skill
git -C ~/src/security-audit-skill checkout ff8913c
mkdir -p ~/.claude/skills
cp -rL ~/src/security-audit-skill/skills/security-audit ~/.claude/skills/security-audit
```

Then, from a container with this repo mounted read-only at `/src/tuftlynx` and one writable output folder
(upstream `containers/README.md` has a ready kit):

```
security audit /src/tuftlynx
write a threat model file for /src/tuftlynx
```

Give the agent `docs/threat-model.md` as the starting threat model. Upstream estimates 20 to 40 minutes for a small
repository and says two runs find different defects, so run it twice and merge the reports.

## What to do with the report

- Each confirmed finding becomes an issue, then a test that reproduces it (`tdd` skill), then the fix.
- Findings that change the threat model update `docs/threat-model.md` and, if needed, `requirements.csv`.
- Keep the report out of the public repo until the findings are fixed (CRA Annex I Part II (4) asks to disclose
  fixed vulnerabilities once an update is available).

## Last run

2026-12-21, before the first public version: one automated run of the skill by an AI model (`claude-opus-5-5`):
unit review of all 8 units, second check, cross-unit pass and variant search. The skill's lifecycle, entry-point,
history and dependency passes and a second cross-unit round were not run; dependency advisories were checked with
`cargo deny` (RustSec) instead of the skill's OSV step. The second check, also a model, confirmed nine findings (one
high, four medium, four low). Seven are fixed in the first public version (WM-SEC-12 to WM-SEC-15, pinned CI
actions). For password guessing on the broker, failed logins are now logged and `deploy/README.md` advises an attempt
limiter; the repository ships none. The per-node publish limit at the broker is not fixed: it is a residual risk in
`threat-model.md`. This was an automated review, not an independent or third-party audit and not a certification,
and Cloudflare did not run or review it. It does not show that no other vulnerabilities exist.
