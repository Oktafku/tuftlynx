//! `wm-evidence merge --release R [--commit C] --out results.json`: joins the recorded values into one Snoutfox
//! results file. `wm-evidence put REQ METRIC VALUE SOURCE`: records a value measured outside the tests (CI steps).
//! `wm-evidence sbom PACKAGE SBOM METADATA`: fails if the SBOM leaves out a direct dependency of the package.
//! `wm-evidence osv ANY_VERSION THIS_VERSION REASONS VERSION SYSTEM`: records how many entries OSV lists for the broker
//! package without a written reason (WM-VUL-04). The first two are files with OSV's answers, one per list asked.
#![expect(clippy::print_stderr, reason = "a CLI reports on stderr")]

use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Deserializer, Value};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("merge") => merge(&args[1..]),
        Some("put") if args.len() == 5 => args[3]
            .parse::<f64>()
            .map_err(|e| format!("value: {e}"))
            .and_then(|v| wm_evidence::record(&args[1], &args[2], v, &args[4]).map_err(|e| e.to_string())),
        Some("sbom") if args.len() == 4 => sbom(&args[1], &args[2], &args[3]),
        Some("osv") if args.len() == 6 => osv(&args[1], &args[2], &args[3], &args[4], &args[5]),
        _ => Err(
            "usage: wm-evidence merge --release R [--commit C] --out FILE | put REQ METRIC VALUE SOURCE \
             | sbom PACKAGE SBOM METADATA | osv ANY_VERSION THIS_VERSION REASONS VERSION SYSTEM"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("wm-evidence: {e}");
            ExitCode::from(2)
        }
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn sbom(package: &str, sbom: &str, metadata: &str) -> Result<(), String> {
    let gaps = wm_evidence::sbom_gaps(&read_json(Path::new(sbom))?, &read_json(Path::new(metadata))?, package)?;
    if gaps.is_empty() {
        Ok(())
    } else {
        Err(format!("{sbom} does not list {}", gaps.join(", ")))
    }
}

fn osv(any_version: &str, this_version: &str, reasons: &str, version: &str, system: &str) -> Result<(), String> {
    let answers = |path: &str| {
        let all: Result<Vec<Value>, _> = Deserializer::from_str(&read(Path::new(path))?).into_iter().collect();
        all.map_err(|e| format!("{path}: {e}"))
    };
    let text = read(Path::new(reasons))?;
    let entries = wm_evidence::osv_entries(&answers(any_version)?, &answers(this_version)?, version, &text)
        .map_err(|e| format!("mosquitto {version}, {system}: {e}"))?;
    for (id, reason) in &entries {
        eprintln!(
            "{id}: {}",
            reason.as_deref().unwrap_or("no reason written, so it counts")
        );
    }
    let excepted = entries.values().flatten().count();
    let findings = u32::try_from(entries.len() - excepted).map_err(|e| e.to_string())?;
    let source = format!("OSV: mosquitto {version}, {system}; entries excepted in {reasons}: {excepted}");
    wm_evidence::record("WM-VUL-04", "broker_findings", findings.into(), &source).map_err(|e| e.to_string())
}

fn merge(args: &[String]) -> Result<(), String> {
    let release = flag(args, "--release").ok_or("--release is required")?;
    let out = flag(args, "--out").ok_or("--out is required")?;
    let dir = wm_evidence::evidence_dir();
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    let mut results = Vec::new();
    for p in &paths {
        results.push(read_json(p)?);
    }
    let mut doc = serde_json::json!({
        "schema": "evidence-results/0",
        "release": release,
        "generated_at": utc_now(),
        "results": results,
    });
    if let Some(commit) = flag(args, "--commit") {
        doc["commit"] = commit.into();
    }
    let mut text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    text.push('\n');
    fs::write(out, text).map_err(|e| format!("{out}: {e}"))
}

/// Current time as `YYYY-MM-DDTHH:MM:SSZ` (civil-from-days, H. Hinnant's algorithm).
fn utc_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let z = i64::try_from(days).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
