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
