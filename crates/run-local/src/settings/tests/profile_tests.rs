use super::*;

#[test]
fn malformed_role_settings_are_refused_with_the_role_and_field() {
    for (setting, field) in [
        ("model = \"--other\"", "model"),
        ("reasoning_effort = \" \"", "reasoning_effort"),
        ("timeout = \"0s\"", "timeout"),
        ("timeout = \"9223372036854775808s\"", "timeout"),
    ] {
        let text = format!("[run.reviewer_profile]\n{setting}\n{CHECK}");
        let error = RunSettings::parse(&text).unwrap_err().to_string();
        assert!(
            error.contains("reviewer_profile") && error.contains(field),
            "{error}"
        );
    }
    let zero = format!("[run]\ntokens = 0\n{CHECK}");
    assert!(
        RunSettings::parse(&zero)
            .unwrap_err()
            .to_string()
            .contains("token")
    );
}

#[test]
fn role_profiles_preserve_legacy_hosts_and_limits() {
    let legacy = format!(
        "[run]\nimplementer = \"alpha\"\nreviewer = \"beta\"\ntime = \"8m\"\nrounds = 0\nbudget_usd = 1.5\n{CHECK}"
    );
    let old = RunSettings::parse(&legacy).unwrap();
    let configured = RunSettings::parse(&format!(
        "{legacy}\n[run.implementer_profile]\nmodel = \"example-1\"\nreasoning_effort = \"medium\"\ntimeout = \"7m\"\n"
    )).unwrap();
    assert_eq!(configured.implementer.as_deref(), Some("alpha"));
    assert_eq!(configured.reviewer.as_deref(), Some("beta"));
    assert_eq!(configured.limits, old.limits);
    assert_eq!(
        configured.implementer_profile.timeout,
        Some(Duration::minutes(7))
    );
    assert_eq!(configured.reviewer_profile.timeout, None);
}
