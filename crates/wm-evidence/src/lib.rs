//! Measured values for requirement evidence.
//!
//! Tests that measure a requirement's metric call [`record`]. Each call writes one small JSON file to the evidence
//! directory (`target/evidence/` in the workspace, or `$WM_EVIDENCE_DIR`), so tests running in separate processes
//! never write the same file. `wm-evidence merge` then builds the Snoutfox results file (`evidence-results/0`).

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::PathBuf;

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

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}
