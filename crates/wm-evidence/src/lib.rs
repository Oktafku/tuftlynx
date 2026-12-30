//! Measured values for requirement evidence.
//!
//! Tests that measure a requirement's metric call [`record`]. Each call writes one small JSON file to the evidence
//! directory (`target/evidence/` in the workspace, or `$WM_EVIDENCE_DIR`), so tests running in separate processes
//! never write the same file. `wm-evidence merge` then builds the Snoutfox results file (`evidence-results/0`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

/// The directory measured values are written to.
pub fn evidence_dir() -> PathBuf {
    std::env::var_os("WM_EVIDENCE_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/evidence"),
        PathBuf::from,
    )
}

/// Records one measured value for a requirement.
///
/// `source` names where the value comes from (a test path), so the report can point to it.
///
/// # Errors
///
/// Returns an error if the value is not finite or the evidence file can't be written.
pub fn record(requirement: &str, metric: &str, value: f64, source: &str) -> io::Result<()> {
    if !value.is_finite() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{requirement}: value must be finite"),
        ));
    }
    let dir = evidence_dir();
    fs::create_dir_all(&dir)?;
    let item = serde_json::json!({"requirement": requirement, "metric": metric, "value": value, "source": source});
    fs::write(dir.join(format!("{requirement}.json")), item.to_string())
}

/// Names the direct dependencies of `package` that a `CycloneDX` SBOM does not list.
///
/// `metadata` is the output of `cargo metadata`. Dependencies used only by tests or build scripts don't count.
///
/// # Errors
///
/// Returns an error if `sbom` is not `CycloneDX` or `metadata` has no such package.
pub fn sbom_gaps(sbom: &Value, metadata: &Value, package: &str) -> Result<Vec<String>, String> {
    if sbom["bomFormat"] != "CycloneDX" {
        return Err("not a CycloneDX file".into());
    }
    let listed: HashSet<&str> = items(&sbom["components"]).filter_map(|c| c["name"].as_str()).collect();
    let direct = items(&metadata["packages"])
        .find(|p| p["name"] == package)
        .ok_or_else(|| format!("no package {package} in the cargo metadata"))?;
    Ok(items(&direct["dependencies"])
        .filter(|d| d["kind"].is_null())
        .filter_map(|d| d["name"].as_str())
        .filter(|name| !listed.contains(name))
        .map(str::to_owned)
        .collect())
}

/// The written reasons why OSV entries for the broker package may stay (`deploy/mosquitto-osv.toml`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reasons {
    package_version: String,
    #[serde(default)]
    entry: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    reason: String,
}

/// Names what OSV lists for `version` of the broker package, each entry with the reason why it may stay, if one is
/// written.
///
/// `any_version` and `this_version` are OSV's answers without and with the version, one for each list asked. `reasons`
/// is the text of `deploy/mosquitto-osv.toml`; it counts only for the package version it was written for.
///
/// # Errors
///
/// Returns an error if no list knows the package in any version, because then an empty answer comes from the wrong
/// list. Also if an answer has more pages or `reasons` is not in the expected form.
pub fn osv_entries(
    any_version: &[Value],
    this_version: &[Value],
    version: &str,
    reasons: &str,
) -> Result<BTreeMap<String, Option<String>>, String> {
    if osv_ids(any_version)?.is_empty() {
        return Err("none of the OSV lists knows this package, so an empty answer says nothing about it".into());
    }
    let Reasons { package_version, entry } = toml::from_str(reasons).map_err(|e| e.to_string())?;
    let mut written: HashMap<String, String> = entry
        .into_iter()
        .filter(|e| package_version == version && !e.reason.trim().is_empty())
        .map(|e| (e.id, e.reason))
        .collect();
    Ok(osv_ids(this_version)?
        .into_iter()
        .map(|id| (id.to_owned(), written.remove(id)))
        .collect())
}

fn osv_ids(answers: &[Value]) -> Result<BTreeSet<&str>, String> {
    if answers.iter().any(|a| !a["next_page_token"].is_null()) {
        return Err("an OSV answer has more pages, which this check does not read".into());
    }
    Ok(answers
        .iter()
        .flat_map(|a| items(&a["vulns"]))
        .filter_map(|v| v["id"].as_str())
        .collect())
}

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}
