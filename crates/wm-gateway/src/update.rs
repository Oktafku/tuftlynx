//! Update check (WM-VUL-05): compares the installed version with the published releases. Tells, never installs.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

/// Where releases are published, for people.
pub const RELEASES_PAGE: &str = "https://github.com/Oktafku/tuftlynx/releases";
const RELEASES_API: &str = "https://api.github.com/repos/Oktafku/tuftlynx/releases?per_page=100";
/// Largest answer read, bytes.
const MAX_ANSWER: u64 = 8 * 1024 * 1024;

/// What the release notes say about security fixes in the releases newer than the installed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// At least one newer release fixes a vulnerability.
    Yes,
    /// Every newer release says that it fixes none.
    No,
    /// None says yes, and at least one does not say.
    Unstated,
}

/// An available update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    /// Newest published version.
    pub version: String,
    /// Whether updating fixes a vulnerability.
    pub security: Security,
}

impl fmt::Display for Update {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let security = match self.security {
            Security::Yes => "Updating fixes a security problem.",
            Security::No => "The release notes list no security fix.",
            Security::Unstated => "The release notes don't say whether it fixes a security problem.",
        };
        write!(f, "Tuftlynx {} is available. {security} {RELEASES_PAGE}", self.version)
    }
}

/// Why the check gave no answer.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The answer is not a list of releases.
    #[error("unexpected answer from the release server: {0}")]
    Format(#[from] serde_json::Error),
    /// No connection, or the server refused.
    #[error("could not reach the release server: {0}")]
    Http(#[from] ureq::Error),
    /// The installed version is not of the form `1.2.3`.
    #[error("installed version {0:?} is not of the form 1.2.3")]
    Installed(String),
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
}

/// Asks GitHub for the published releases and finds the update from version `installed`. Trusts the certificates of
/// the operating system. Sends neither the installed version nor anything about the site.
///
/// # Errors
/// If the server can't be reached or its answer is not understood.
pub fn check(installed: &str) -> Result<Option<Update>, UpdateError> {
    let roots: Vec<_> = rustls_native_certs::load_native_certs()
        .certs
        .iter()
        .map(|c| Certificate::from_der(c).to_owned())
        .collect();
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&roots))
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("tuftlynx-check-update")
        .tls_config(tls)
        .build()
        .into();
    let answer = agent
        .get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER)
        .read_to_vec()?;
    find(installed, &answer)
}

/// Finds the update from version `installed` in `releases`, the JSON list of GitHub's releases API. Tags
/// other than `v1.2.3` are ignored; GitHub's pre-release mark is not, because a proof of concept may carry it.
///
/// # Errors
/// If `releases` is not such a list, or `installed` is not of the form `1.2.3`.
pub fn find(installed: &str, releases: &[u8]) -> Result<Option<Update>, UpdateError> {
    let current = parse(installed).ok_or_else(|| UpdateError::Installed(installed.to_owned()))?;
    let releases: Vec<Release> = serde_json::from_slice(releases)?;
    let newer: Vec<_> = releases
        .iter()
        .filter_map(|r| Some((parse(r.tag_name.strip_prefix('v')?)?, stated(r.body.as_deref()))))
        .filter(|(version, _)| *version > current)
        .collect();
    let Some((major, minor, patch)) = newer.iter().map(|(version, _)| *version).max() else {
        return Ok(None);
    };
    let security = if newer.iter().any(|(_, s)| *s == Security::Yes) {
        Security::Yes
    } else if newer.iter().all(|(_, s)| *s == Security::No) {
        Security::No
    } else {
        Security::Unstated
    };
    Ok(Some(Update {
        version: format!("{major}.{minor}.{patch}"),
        security,
    }))
}

/// Parses `1.2.3`.
fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let parsed = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(parsed)
}

/// Reads the line `Security update: yes` or `Security update: no` from release notes (docs/releasing.md).
fn stated(notes: Option<&str>) -> Security {
    let lines = notes.unwrap_or_default().lines();
    let says = |answer: &str| {
        lines
            .clone()
            .any(|l| l.replace('*', "").trim().eq_ignore_ascii_case(answer))
    };
    if says("Security update: yes") {
        Security::Yes
    } else if says("Security update: no") {
        Security::No
    } else {
        Security::Unstated
    }
}

#[cfg(test)]
mod tests {
    use super::{Security, Update, find};

    /// Releases as GitHub lists them: tag and notes.
    fn list(releases: &[(&str, &str)]) -> Vec<u8> {
        let list: Vec<_> = releases
            .iter()
            .map(|(tag, notes)| serde_json::json!({"tag_name": tag, "body": notes, "id": 1}))
            .collect();
        serde_json::to_vec(&list).unwrap()
    }

    fn update(version: &str, security: Security) -> Update {
        Update {
            version: version.to_owned(),
            security,
        }
    }

    mod wm_vul_05 {
        use super::{Security, find, list, update};

        #[test]
        fn a_newer_release_is_reported_and_versions_compare_as_numbers() {
            let releases = list(&[("v0.9.0", "Security update: no"), ("v0.10.0", "Security update: no")]);
            assert_eq!(find("0.9.0", &releases).unwrap(), Some(update("0.10.0", Security::No)));
        }

        #[test]
        fn nothing_is_reported_when_no_release_is_newer() {
            assert_eq!(find("0.1.0", b"[]").unwrap(), None);
            let releases = list(&[("v0.1.0", ""), ("v0.0.9", "Security update: yes")]);
            assert_eq!(find("0.1.0", &releases).unwrap(), None);
        }

        #[test]
        fn a_security_fix_in_a_skipped_release_counts() {
            let releases = list(&[
                ("v0.3.0", "Security update: no"),
                ("v0.2.0", "Fixes a flood.\r\n\r\n**Security update:** yes\r\n"),
                ("v0.1.0", "Security update: no"),
            ]);
            assert_eq!(find("0.1.0", &releases).unwrap(), Some(update("0.3.0", Security::Yes)));
        }

        #[test]
        fn notes_that_do_not_say_are_not_taken_as_no() {
            for notes in ["Faster start.", "Security update: yes or no?", ""] {
                let releases = list(&[("v0.3.0", "Security update: no"), ("v0.2.0", notes)]);
                assert_eq!(
                    find("0.1.0", &releases).unwrap(),
                    Some(update("0.3.0", Security::Unstated)),
                    "{notes:?}"
                );
            }
            let no_notes = br#"[{"tag_name": "v0.2.0", "body": null}]"#;
            assert_eq!(
                find("0.1.0", no_notes).unwrap(),
                Some(update("0.2.0", Security::Unstated))
            );
        }

        #[test]
        fn a_plain_version_counts_also_when_github_marks_it_as_a_pre_release() {
            let releases = br#"[{"tag_name": "v0.2.0", "prerelease": true, "body": "Security update: yes"}]"#;
            assert_eq!(find("0.1.0", releases).unwrap(), Some(update("0.2.0", Security::Yes)));
        }

        #[test]
        fn release_candidates_and_other_tags_are_ignored() {
            let releases = list(&[
                ("v0.3.0-rc1", "Security update: yes"),
                ("nightly", "Security update: yes"),
            ]);
            assert_eq!(find("0.1.0", &releases).unwrap(), None);
        }

        #[test]
        fn an_error_answer_is_not_taken_as_up_to_date() {
            assert!(find("0.1.0", br#"{"message": "API rate limit exceeded"}"#).is_err());
        }
    }
}
