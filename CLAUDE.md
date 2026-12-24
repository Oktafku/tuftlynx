# Tuftlynx

Workshop environment monitor, step 1 (simulated sensors), and the demo project for Snoutfox. What it does:
`README.md`. Requirements: `requirements/requirements.csv` (how to read: `requirements/README.md`). Design and seams:
`docs/design.md`. Decisions: `docs/adr/`. Terms: `GLOSSARY.md`.

Code, docs, examples and commit messages use only public data. Maintainer-only checks live in `CLAUDE.local.md`
(not committed).

## House rules

- **The claim is fixed:** indicative continuous monitoring between accredited-lab measurements. Never write
  "compliant", "BHP compliance", "certified" or "measurement" for what the device does, in code, docs or output.
- **Every requirement has a reason and a source.** Thresholds cite the paragraph (`packs/`). Values from paid
  standards (PN-EN, IEC) are cited by number only and never copied. Clause mappings are informative, not legal advice.
- **No audio, ever.** Microphone samples become levels on the node. Nothing may add a path that stores or sends
  samples (`WM-SEC-06`).
- **`wm-node` core stays `no_std`** with no heap, so step 2 can run it on a microcontroller. Host-only code (the
  simulator) lives behind the `sim` feature or in its own binary.
- **No `unsafe`.** The workspace forbids it.
- **New dependency:** check it with `cargo deny check` and say why in the PR. A new dependency of `wm-node` core also
  needs `no_std` support and an ADR line.
- **Test first (TDD).** Red, then green, one slice at a time, at the seams listed in `docs/design.md`. A test that
  verifies a requirement lives in a module named after the requirement ID in snake case (`mod wm_sec_02 { ... }`),
  so Snoutfox links it. Expected values come from an independent source (the regulation, a worked example), never
  recomputed the way the code does it.
- **Docs move with the code.** Update `docs/design.md`, the README diagram and `GLOSSARY.md` when behaviour or terms
  change. A new decision gets an ADR (`docs/adr/`, format in `.claude/skills/domain-modeling/ADR-FORMAT.md`).
- **Work on a branch and open a PR.** A maintainer merges.

## Quality gates (run before every commit; CI runs the same)

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo nextest run --workspace --profile ci          # JUnit XML in target/nextest/ci/junit.xml
cargo deny check
uvx snoutfox@0.2.0 validate --requirements requirements/requirements.csv \
  --pack cra --pack packs/pl-ndn.toml --pack packs/pl-bhp.toml \
  --pack packs/pl-pomiary.toml --pack packs/pl-halas.toml --pack packs/eu-noise.toml
```

Before asking for a merge, read both diagrams (README, `docs/design.md`) against the code.

## Skills in `.claude/skills/`

| Skill | Use it for |
|---|---|
| `ponytail` | Smallest complete change. Default mode for code work here |
| `ponytail-review` | Lean review of a change or PR before asking for a merge |
| `ponytail-audit` | Whole-repo audit at each milestone end. Report only, changes nothing |
| `tdd` | The red-green loop: good tests, seams, anti-patterns |
| `rust-best-practices` | Any Rust you write or change: idioms, errors, API shape, lints |
| `rust-review` | Review of Rust code with rule-cited findings |
| `codebase-design` | Module depth, seams and interfaces when a design is in question |
| `domain-modeling` | Changing `GLOSSARY.md` or writing an ADR |
| `diagnosing-bugs` | Hard bugs and performance regressions: build a feedback loop first |
| `humanizer` | Strip AI-writing tells from README and docs. Keeps every fact |

Security review before the repo goes public: Cloudflare's `security-audit` skill, run from outside this repo
(`docs/security-audit.md`). Sources and pinned commits: `.claude/skills/SOURCES.md`.

## Coding guidelines (Karpathy)

From [forrestchang/andrej-karpathy-skills](https://github.com/forrestchang/andrej-karpathy-skills) (MIT), based on
Andrej Karpathy's notes on LLM coding pitfalls. They bias toward caution over speed; for trivial tasks, use judgment.

### 1. Think before coding

Don't assume. Don't hide confusion. Surface tradeoffs.

- State your assumptions explicitly. If uncertain, ask.
- If multiple interpretations exist, present them; don't pick silently.
- If a simpler approach exists, say so. Push back when warranted.
- If something is unclear, stop. Name what's confusing. Ask.

### 2. Simplicity first

Minimum code that solves the problem. Nothing speculative.

- No features beyond what was asked.
- No abstractions for single-use code.
- No "flexibility" or "configurability" that wasn't requested.
- No error handling for impossible scenarios.
- If you write 200 lines and it could be 50, rewrite it.

### 3. Surgical changes

Touch only what you must. Clean up only your own mess.

- Don't "improve" adjacent code, comments or formatting. Don't refactor what isn't broken.
- Match existing style, even if you'd do it differently.
- If you notice unrelated dead code, mention it; don't delete it.
- Remove imports, variables and functions that your own change made unused.

The test: every changed line should trace directly to the request.

### 4. Goal-driven execution

Define success criteria. Loop until verified.

- "Add validation" → write tests for invalid inputs, then make them pass.
- "Fix the bug" → write a test that reproduces it, then make it pass.
- "Refactor X" → tests pass before and after.
- For multi-step tasks, state a brief plan: `1. [step] → verify: [check]`.
