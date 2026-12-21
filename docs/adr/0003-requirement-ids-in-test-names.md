# Requirement IDs as test module names

A test that verifies a requirement lives in a module named after the requirement ID in snake case, for example
`mod wm_sec_03 { #[test] fn replayed_counter_is_rejected() {} }`. cargo-nextest writes the full path
(`...::wm_sec_03::replayed_counter_is_rejected`) into its JUnit XML, and Snoutfox links the test case to `WM-SEC-03`.
Rust identifiers can't contain `-` and are lower case by convention, so the IDs in `requirements.csv` keep their
usual `WM-SEC-03` form and Snoutfox matches them ignoring case and treating `-` and `_` alike (Snoutfox 0.1.1 and
later; CI pins that release).

## Considered options

- **IDs written in snake case in the requirements file**: works with any Snoutfox version but makes the IDs unlike
  every requirements tool export.
- **A JUnit property per test**: nextest has no way to attach properties to a test case.
