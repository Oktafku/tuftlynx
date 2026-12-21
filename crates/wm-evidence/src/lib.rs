//! Measured values for requirement evidence.
//!
//! Tests that measure a requirement's metric call [`record`]. Each call writes one small JSON file to the evidence
//! directory (`target/evidence/` in the workspace, or `$WM_EVIDENCE_DIR`), so tests running in separate processes
//! never write the same file. `wm-evidence merge` then builds the Snoutfox results file (`evidence-results/0`).

use std::fs;
use std::io;
use std::path::PathBuf;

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
