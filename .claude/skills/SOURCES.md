# Skill sources

Vendored copies, read before adding on 2026-12-18. To update one, download it again from the commit you want, read
the diff, then replace the folder and the commit below. Each folder keeps its upstream `LICENSE`.

| Skill folder | Upstream | Commit | Licence | Changes |
|---|---|---|---|---|
| `ponytail`, `ponytail-review`, `ponytail-audit` | DietrichGebert/ponytail, `skills/` (same copy as the Snoutfox repo) | c018488 | MIT | none |
| `humanizer` | blader/humanizer v4.0.0 (same copy as the Snoutfox repo) | a32f244 | MIT | none |
| `tdd`, `domain-modeling`, `codebase-design`, `diagnosing-bugs` | mattpocock/skills, `skills/engineering/` | 349eb10 | MIT | `agents/` folders (Codex manifests) left out |
| `rust-best-practices`, `rust-review` | morganlinton/BeautifulRust, `skills/` | 3557764 | MIT | `evals/` folders left out; workspace lints in `Cargo.toml` and `clippy.toml` follow its `lints/` |
| Karpathy guidelines (in `CLAUDE.md`) | forrestchang/andrej-karpathy-skills | 2c60614 | MIT (declared in README) | condensed into `CLAUDE.md` |

## Used but not vendored

| Skill | Upstream | Commit | Why not in this repo |
|---|---|---|---|
| `security-audit` | cloudflare/security-audit-skill, `skills/security-audit/` | ff8913c | Security review before the repo goes public. Upstream says to start the auditing agent outside the audited repository and in a disposable container, so it is installed per run, not committed here. Steps: `docs/security-audit.md` |
| `ui-ux-pro-max` | nextlevelbuilder/ui-ux-pro-max-skill | babcba7 | Step 1 has no user interface. Add it when a gateway dashboard is planned |

Left out on purpose from mattpocock/skills: `code-review` and `to-tickets` (they expect an issue tracker set up by
`setup-matt-pocock-skills`), `implement`, `pr` and `wizard` (they drive the whole flow, push or comment on their own;
a maintainer reviews and merges here). From BeautifulRust: `rust-port` (nothing to port).

## Licence notice: Karpathy guidelines (in `CLAUDE.md`)

Upstream (forrestchang/andrej-karpathy-skills, commit 2c60614) states its licence as "MIT" in its README and ships no
LICENSE file or copyright line. Notice reproduced here for the copy in `CLAUDE.md`:

Copyright (c) the andrej-karpathy-skills contributors (https://github.com/forrestchang/andrej-karpathy-skills)

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
