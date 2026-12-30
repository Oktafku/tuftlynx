//! Release checks on files at the repository root.

mod wm_vul_03 {
    fn security_md() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../SECURITY.md")).expect("SECURITY.md exists")
    }

    #[test]
    fn security_policy_says_how_to_report_privately() {
        let text = security_md();
        assert!(text.contains("## Reporting a vulnerability"), "no reporting section");
        assert!(
            text.contains("private vulnerability reporting"),
            "no private contact channel"
        );
        assert!(
            text.contains("info@bugzapper-testing.com"),
            "no contact for people without a GitHub account"
        );
        assert!(
            text.contains("do not open a public issue"),
            "no coordinated disclosure ask"
        );
    }

    #[test]
    fn security_policy_says_what_reporters_can_expect() {
        let text = security_md();
        assert!(text.contains("## What happens next"), "no expectations section");
        assert!(text.contains("acknowledgement within"), "no acknowledgement time");
        assert!(text.contains("advisory"), "no advisory after the fix");
    }
}

mod wm_vul_01 {
    use serde_json::{Value, json};
    use wm_evidence::sbom_gaps;

    /// `cargo metadata` for a package with two direct dependencies and one used only by its tests.
    fn metadata() -> Value {
        json!({"packages": [{"name": "app", "dependencies": [
            {"name": "alpha", "kind": null},
            {"name": "beta", "kind": null},
            {"name": "test-helper", "kind": "dev"},
        ]}]})
    }

    fn sbom(components: &Value) -> Value {
        json!({"bomFormat": "CycloneDX", "components": components})
    }

    #[test]
    fn sbom_with_every_direct_dependency_has_no_gaps() {
        let sbom = sbom(&json!([{"name": "alpha"}, {"name": "beta"}, {"name": "indirect"}]));
        assert_eq!(sbom_gaps(&sbom, &metadata(), "app"), Ok(vec![]));
    }

    #[test]
    fn empty_sbom_misses_every_direct_dependency() {
        let gaps = Ok(vec!["alpha".to_owned(), "beta".to_owned()]);
        assert_eq!(sbom_gaps(&sbom(&json!([])), &metadata(), "app"), gaps);
        assert_eq!(sbom_gaps(&json!({"bomFormat": "CycloneDX"}), &metadata(), "app"), gaps);
    }

    #[test]
    fn missing_direct_dependency_is_named() {
        let sbom = sbom(&json!([{"name": "alpha"}]));
        assert_eq!(sbom_gaps(&sbom, &metadata(), "app"), Ok(vec!["beta".to_owned()]));
    }

    #[test]
    fn other_formats_and_unknown_packages_are_errors() {
        assert!(sbom_gaps(&json!({"components": []}), &metadata(), "app").is_err());
        assert!(sbom_gaps(&sbom(&json!([])), &metadata(), "other").is_err());
    }
}

mod wm_vul_04 {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use serde_json::{Value, json};
    use wm_evidence::osv_entries;

    /// The reasons file for package version 1.0-1, with a reason for entry A.
    const REASONS: &str = r#"
        package_version = "1.0-1"
        [[entry]]
        id = "A"
        reason = "Concerns a part this set-up does not use."
    "#;

    /// What OSV answers for one list. It leaves out `vulns` when it has none.
    fn answer(ids: &[&str]) -> Value {
        if ids.is_empty() {
            return json!({});
        }
        json!({"vulns": ids.iter().map(|id| json!({"id": id, "details": "text"})).collect::<Vec<_>>()})
    }

    /// The entries without a written reason, which are the ones that count.
    fn open(lists: &[Value], version: &str, reasons: &str) -> Vec<String> {
        let entries =
            osv_entries(&[answer(&["A", "B"])], lists, version, reasons).expect("a list that knows the package");
        entries
            .into_iter()
            .filter(|(_, reason)| reason.is_none())
            .map(|(id, _)| id)
            .collect()
    }

    #[test]
    fn lists_that_do_not_know_the_package_give_an_error_and_no_zero() {
        let nothing = [answer(&[]), answer(&[])];
        assert!(osv_entries(&nothing, &nothing, "1.0-1", REASONS).is_err());
    }

    #[test]
    fn a_known_package_without_entries_for_this_version_counts_zero() {
        assert_eq!(
            open(&[answer(&[]), answer(&[])], "1.0-1", REASONS),
            Vec::<String>::new()
        );
    }

    #[test]
    fn entries_of_every_list_count_once() {
        let lists = [answer(&["B"]), answer(&["B", "C"])];
        assert_eq!(open(&lists, "1.0-1", REASONS), ["B", "C"]);
    }

    #[test]
    fn a_written_reason_counts_only_for_the_package_version_it_names() {
        let lists = [answer(&["A"])];
        assert_eq!(open(&lists, "1.0-1", REASONS), Vec::<String>::new());
        assert_eq!(open(&lists, "1.0-2", REASONS), ["A"]);
    }

    #[test]
    fn an_empty_reason_is_no_reason() {
        let empty = REASONS.replace("Concerns a part this set-up does not use.", " ");
        assert_eq!(open(&[answer(&["A"])], "1.0-1", &empty), ["A"]);
    }

    #[test]
    fn an_answer_with_more_pages_is_an_error() {
        let first_page = json!({"vulns": [{"id": "A"}], "next_page_token": "x"});
        assert!(osv_entries(&[answer(&["A"])], &[first_page], "1.0-1", REASONS).is_err());
    }

    /// Runs `wm-evidence osv` on two lists, the second of which holds `ids`, and returns the evidence it writes.
    fn evidence(name: &str, ids: &[&str]) -> Value {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::create_dir_all(&dir).expect("temp dir");
        let file = |name: &str, text: String| {
            fs::write(dir.join(name), text).expect("input file");
            dir.join(name)
        };
        let status = Command::new(env!("CARGO_BIN_EXE_wm-evidence"))
            .arg("osv")
            .arg(file("any.json", format!("{}{}", answer(&[]), answer(&["A", "B"]))))
            .arg(file("this.json", format!("{}{}", answer(&[]), answer(ids))))
            .arg(file("reasons.toml", REASONS.into()))
            .args(["1.0-1", "Ubuntu 26.04"])
            .env("WM_EVIDENCE_DIR", &dir)
            .status()
            .expect("wm-evidence runs");
        assert!(status.success(), "{status}");
        serde_json::from_str(&fs::read_to_string(dir.join("WM-VUL-04.json")).expect("evidence")).expect("JSON")
    }

    #[test]
    fn the_command_records_the_count_and_says_what_it_left_out() {
        let two = evidence("two", &["A", "B"]);
        assert_eq!(two["metric"], "broker_findings");
        assert_eq!(two["value"].to_string(), "1.0");
        let source = two["source"].as_str().expect("source");
        assert!(
            source.starts_with("OSV: mosquitto 1.0-1, Ubuntu 26.04; entries excepted in "),
            "{source}"
        );
        assert!(source.ends_with("reasons.toml: 1"), "{source}");
        assert_eq!(evidence("one", &["A"])["value"].to_string(), "0.0");
    }
}

mod wm_sec_16 {
    use std::path::Path;

    #[test]
    fn every_crate_takes_the_workspace_ban_on_unsafe_code() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |p: &Path| std::fs::read_to_string(p).expect("manifest");
        assert!(read(&root.join("Cargo.toml")).contains("\nunsafe_code = \"forbid\"\n"));
        let mut crates = 0;
        for dir in std::fs::read_dir(root.join("crates")).expect("crates/") {
            let manifest = dir.expect("crate").path().join("Cargo.toml");
            assert!(
                read(&manifest).contains("[lints]\nworkspace = true"),
                "{} has lints of its own",
                manifest.display()
            );
            crates += 1;
        }
        assert!(crates > 0, "no crates found");
    }
}
