# Contributing

Proof of concept maintained by Bug Zapper. Read `CLAUDE.md` for the house rules; they apply to people too.

## Set up

```bash
rustup show                                  # installs the toolchain from rust-toolchain.toml
cargo install --locked cargo-nextest cargo-deny cargo-cyclonedx
sudo apt install mosquitto                   # broker for the system tests (macOS: brew install mosquitto)
# install uv (https://docs.astral.sh/uv/): `uvx snoutfox@1.1.0` runs the requirement checks
git config commit.template .gitmessage       # optional
```

## Before you push

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo nextest run --workspace --profile ci
cargo deny check
```

Changed `wm-node`, `wm-shared` or `firmware/`? Run the firmware step of `.github/workflows/ci.yml` too.

CI runs the same plus the load tests, the SBOMs, a check of the broker for known vulnerabilities and `snoutfox check`
(`.github/workflows/ci.yml`). It also runs every Monday, to catch advisories published since the last change.

## How to add or change behaviour

1. Find or add the requirement in `requirements/requirements.csv`, with its reason and source.
2. Write a failing test in a module named after the requirement ID (`mod wm_fun_07 { ... }`).
3. Make it pass with the smallest change. Refactor only when green.
4. Update `docs/design.md`, the README diagram and `GLOSSARY.md` if behaviour or terms changed.

## Branches and commits

Branch: `<type>/<short-topic>`. Commit subject: `<type>: <what changes>` (imperative, at most 72 characters).

| Type | Use it for |
|---|---|
| `feat` | New behaviour |
| `fix` | A bug fix |
| `req` | Requirements or clause packs |
| `docs` | Documentation only |
| `test` | Tests only |
| `ci` | CI and build configuration |
| `chore` | Dependency bumps, tooling |
