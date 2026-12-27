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
        let error = parsed(&text).unwrap_err().to_string();
        assert!(
            error.contains("reviewer_profile") && error.contains(field),
            "{error}"
        );
    }
    let zero = format!("[run]\ntokens = 0\n{CHECK}");
    assert!(parsed(&zero).unwrap_err().to_string().contains("token"));
}

#[test]
fn role_profiles_preserve_legacy_hosts_and_limits() {
    let legacy = format!(
        "[run]\nimplementer = \"alpha\"\nreviewer = \"beta\"\ntime = \"8m\"\nrounds = 0\nbudget_usd = 1.5\n{CHECK}"
    );
    let old = parsed(&legacy).unwrap();
    let configured = parsed(&format!(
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

#[test]
fn a_profile_gives_whole_agents_to_the_roles_it_names_and_leaves_the_others() {
    let file = RunFile::parse(&format!(
        r#"
[run]
implementer = "alpha"
reviewer = "beta"
rounds = 1
[run.implementer_profile]
model = "example-1"
timeout = "7m"
[run.reviewer_profile]
model = "example-2"
[run.profiles.quick.implementer_profile]
reasoning_effort = "low"
[run.profiles.thorough]
implementer = "gamma"
reviewer = "alpha"
[run.profiles.thorough.reviewer_profile]
model = "example-3"
{CHECK}"#
    ))
    .unwrap();
    let names: Vec<&str> = file.profiles().map(ProfileName::as_str).collect();
    assert_eq!(names, ["quick", "thorough"]);
    let agents = |settings: &RunSettings| {
        let role = |program: &Option<String>, profile: &AgentProfile| {
            (program.clone(), profile.model.clone(), profile.timeout)
        };
        [
            role(&settings.implementer, &settings.implementer_profile),
            role(&settings.reviewer, &settings.reviewer_profile),
        ]
    };
    let text = |text: &str| Some(text.to_owned());
    let of = |name: &str| file.with(&ProfileName::parse(name).unwrap());

    let usual = agents(&file.settings);
    let quick = of("quick").unwrap();
    let [implementer, reviewer] = agents(&quick);
    assert_eq!(implementer, (text("alpha"), None, None));
    let effort = quick.implementer_profile.reasoning_effort.as_deref();
    assert_eq!(effort, Some("low"));
    assert_eq!(reviewer, usual[1]);
    assert_eq!(quick.limits, file.settings.limits);
    let kept = quick.profile.as_ref().map(ProfileName::as_str);
    assert_eq!(kept, Some("quick"), "a run is kept to the profile it has");

    let thorough = [
        (text("gamma"), None, None),
        (text("alpha"), text("example-3"), None),
    ];
    assert_eq!(agents(&of("thorough").unwrap()), thorough);
    assert_eq!(of("other"), None);
}

#[test]
fn a_profile_no_run_could_work_with_is_refused_naming_it() {
    let refused = |profiles: &str| {
        let text = format!("{profiles}\n{CHECK}");
        RunFile::parse(&text).unwrap_err()
    };
    let quick = ProfileName::parse("quick").unwrap();
    assert_eq!(
        refused("[run.profiles.quick]"),
        SettingsError::EmptyProfile(quick)
    );
    let options = refused("[run.profiles.quick.reviewer_profile]\nmodel = \"--other\"");
    let options = options.to_string();
    assert!(
        options.starts_with("run.profiles.quick.reviewer_profile: model"),
        "{options}"
    );
    for form in [
        "[run.profiles.Quick]\nreviewer = \"beta\"",
        "[run.profiles.quick]\nreviewer = \"beta\"\nbase = \"main\"",
    ] {
        assert!(matches!(refused(form), SettingsError::Form(_)), "{form}");
    }
    let many = |count: usize| -> String {
        (0..count)
            .map(|number| format!("[run.profiles.p{number}]\nreviewer = \"beta\"\n"))
            .collect()
    };
    assert_eq!(refused(&many(21)), SettingsError::ManyProfiles);
    assert!(RunFile::parse(&format!("{}{CHECK}", many(20))).is_ok());
}
