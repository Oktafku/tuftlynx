## What changes

<!-- One or two sentences. Title format: <type>: <summary> (see CONTRIBUTING.md). -->

## Requirements touched

<!-- IDs from requirements/requirements.csv, e.g. WM-SEC-03. -->

## How I checked it

- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo nextest run --workspace --profile ci`
- [ ] `cargo deny check`
- [ ] Tests written first, in modules named after the requirement IDs
- [ ] Docs updated (`docs/design.md`, README diagram, `GLOSSARY.md`) if behaviour or terms changed
- [ ] Threshold changes cite the paragraph; no "compliant" or "measurement" wording for what the device does
