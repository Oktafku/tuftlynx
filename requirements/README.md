# Requirements

`requirements.csv` is the single list of what the monitor must do. It uses the Snoutfox requirements format
(`docs/formats.md` in the Snoutfox repo), so Snoutfox can judge each CI run against it.

## Columns

| Column | Meaning |
|---|---|
| `id` | `WM-<GROUP>-<NN>`. Never reused; a dropped requirement keeps its number retired |
| `group` | `security` and `vulnerability` (CRA Annex I Parts I and II), `function`, `alarm`, `performance` |
| `statement` | What must hold, in one sentence |
| `metric`, `comparator`, `threshold` | Only for measured requirements. CI writes the measured value to the results file |
| `rationale` | Why this requirement and this value |
| `impact`, `likelihood`, `change` | 1 to 3 each. Snoutfox ranks gaps by their product (1 to 27) |
| `clauses` | `<pack>:<clause>` links to `packs/*.toml` and the Snoutfox CRA pack |
| `component` | `Node`, `Gateway`, `Shared` or `Release` |
| `verification` | `test` (linked tests must pass) or `metric` (measured value against the threshold) |

`group` and `verification` are extra columns: Snoutfox ignores them, people read them.

## How a requirement gets its evidence

- **Test-verified:** a test inside a module named after the ID in snake case, e.g. `mod wm_sec_03 { #[test] fn
  replayed_counter_is_rejected() }`. The JUnit XML from `cargo nextest` carries the name
  `...::wm_sec_03::replayed_counter_is_rejected`, and Snoutfox links it to `WM-SEC-03`.
- **Measured:** a test or CI step writes `{"requirement": "WM-PERF-01", "metric": "alarm_latency_p99_ms", "value":
  ...}` to the results JSON. Snoutfox compares the value with the threshold.

## Requirements for the real device

[`step-2.csv`](step-2.csv) holds the first requirements for step 2, the real device, in the same format (`WM-HW-*`, group
`hardware`). That device does not exist yet, so none of them is met, and each has the lowest risk score. They were also
chosen so that the demo shows every result Snoutfox knows:

| ID | Result | Why |
|---|---|---|
| `WM-HW-01` | fail | The node keeps 10 minutes of readings, and the goal is 60 |
| `WM-HW-02` | no result | It has a limit, but there is no board to measure |
| `WM-HW-03` | untested | It has no limit and no test yet |

CI writes a second report from both files (artifact `evidence-with-step-2`), and its gaps don't fail the run. The check that
can fail the run, and the report of each release, use `requirements.csv` alone.

## Sources

| Pack | Act | Paragraphs used |
|---|---|---|
| `cra` (from Snoutfox) | Regulation (EU) 2024/2847, Cyber Resilience Act | Annex I Part I (1), (2)(a) to (m); Part II (1) to (8) |
| `pl-ndn` | Dz.U. 2018 poz. 1286 (NDS and NDN) | Zał. 1 item 205 (CO2, numbering of Dz.U. 2026 poz. 447); Zał. 2 A.1.3, A.1.4, A.1.5, A.1.7 (noise) |
| `pl-bhp` | Dz.U. 1997 nr 129 poz. 844 (general BHP rules; tekst jednolity Dz.U. 2003 nr 169 poz. 1650) | § 26, § 27 ust. 1, § 30, § 30a ust. 1, 2 and 3, § 32 ust. 1 |
| `pl-pomiary` | Dz.U. 2011 nr 33 poz. 166 (tests and measurements of harmful agents; tekst jednolity Dz.U. 2025 poz. 949) | § 13 ust. 1, § 15 ust. 1 |
| `pl-halas` | Dz.U. 2005 nr 157 poz. 1318 (noise and vibration at work; transposes Directive 2003/10/EC) | Załącznik pkt 1 ppkt 1 and 2, § 6 ust. 1 |
| `eu-noise` | Directive 2003/10/EC (noise at work) | Art. 3(1)(a) to (c), Art. 4 |

Values were read from the published texts. Amendments to the Polish regulations were checked against the Sejm ELI
API (the pack headers list them and the date). The 1000 ppm
ventilation guideline (WM-ALM-06) is not law and has no pack: it comes from the German Environment Agency's indoor-air
guide values for CO2 (Ausschuss für Innenraumrichtwerte, 2008; [list of 2022-07-04](https://www.umweltbundesamt.de/system/files/medien/4031/bilder/dateien/hygienische_leitwerte_0.pdf); original article
Bundesgesundheitsblatt 51 (2008) 1358-1369, doi:10.1007/s00103-008-0707-2), where below 1000 ppm is hygienically
harmless and 1000 to 2000 ppm calls for more ventilation. Answered design questions: `docs/open-points.md`.

## Deliberately not covered

| Topic | Why not |
|---|---|
| Heat stress (WBGT) | Needs a globe and a natural wet-bulb thermometer. Temperature plus humidity can't give it, and an estimate would look like a measurement |
| Humidity limit | No standalone limit found in the texts used. Humidity is recorded only |
| Vibration | Exposure is measured at the tool or the seat, not with a fixed sensor |
| Personal noise exposure | Needs a dosimeter on the worker. The monitor gives room-level values |
| Radio, EMC and hardware rules | Step 2, with real hardware |
