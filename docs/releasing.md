# Releasing

For the maintainer. A release is a version of `main` with programs, and the evidence from its own CI run attached.

1. Set `version` in `Cargo.toml` (`[workspace.package]`), run `cargo check` to update `Cargo.lock`, and merge that
   through a pull request. The first release, 0.1.0, needs no change.
2. Read `docs/user-information.md`, `docs/open-points.md` and the residual risk in `docs/threat-model.md` against the
   code. A known exploitable vulnerability stops the release, unless the maintainer has accepted it for
   this version and the threat model says why, based on severity, exploitability, impact and the risk in use. Cost or
   lack of time is not a reason.
3. On GitHub open **Actions**, **ci**, **Run workflow**, on `main`. The run repeats every check. If all pass, it builds
   the programs, signs their provenance (a public record of file names, hashes and the commit) and drafts a release with
   the programs, the SBOMs, `results.json` and the Snoutfox report.
4. Open the draft under **Releases** and replace each TODO in the notes. Keep the line `Security update: yes` or
   `Security update: no` on a line of its own: `wm-gateway check-update` reads it. Say what changed, what the operator
   has to do, and link the advisory if there is one.
5. Publish. GitHub then creates the tag. Publish soon: the draft belongs to the commit of its run.

To try the build without a release, run the workflow on a branch: it stops after the archive.

GitHub switches off scheduled workflows in a public repository after 60 days without activity. If the Monday run
stops, turn it on again under **Actions**.

## When a release fixes a vulnerability

Prepare the advisory as a draft (**Security**, **Advisories**, **New draft security advisory**), request a CVE there if
others may run the affected version, and publish it together with the release. Hold it back only while operators need
time to update. Text to start from:

```markdown
## Summary
<!-- One sentence: what an attacker can do, and from where. -->

## Affected versions
<!-- For example: up to 0.1.0. Fixed in: 0.1.1. Component: node, gateway, broker configuration. -->

## Impact
<!-- Who is affected and what they can lose. What an attacker needs first: network access, a node account, a key. -->

## Severity
<!-- CVSS vector and score, with one line on why. Say whether use in real attacks is known. -->

## What to do
<!-- The update steps, and whether keys or passwords must be replaced. -->

## If you can't update yet
<!-- A workaround, or "none known". -->

## Credit and timeline
<!-- Reporter, if they agree. Dates: reported, confirmed, fixed, published. -->
```
