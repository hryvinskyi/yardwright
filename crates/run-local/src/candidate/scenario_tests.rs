use super::*;

const LEAST: &str = "[[candidates]]\nname = \"release\"\nbase_tag = \"v*\"\nrecipient = \"release\"\n\
                     [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";

fn step(name: &str, command: &str, minutes: Option<u64>) -> Step {
    Step {
        name: name.to_owned(),
        command: command.to_owned(),
        timeout_ms: minutes.map(|minutes| minutes * 60_000),
    }
}

#[test]
fn a_candidate_has_what_the_file_says_and_a_bound_where_it_says_nothing() {
    let whole = "\
        [[candidates]]\nname = \"test\"\nbase = \"origin/main\"\nrecipient = \"staging\"\ntrials = 3\n\
        timeout = \"6h\"\nvariables = [\"CACHE_DIR\"]\nclean = true\n\
        [candidates.changes]\ncommand = \"./tools/approved\"\nvariables = [\"LIST_TOKEN\"]\n\
        [[candidates.prepare]]\nname = \"install\"\ncommand = \"make deps\"\n\
        [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\ntimeout = \"40m\"\n";
    let file = ReleaseFile::parse(&format!("{whole}{LEAST}")).unwrap();
    assert_eq!(file.names().collect::<Vec<_>>(), ["test", "release"]);
    let variables = BTreeSet::from(["CACHE_DIR".to_owned()]);
    let checks = vec![step("tests", "make test", Some(40))];
    let prepare = vec![step("install", "make deps", None)];
    assert_eq!(
        file.named("test"),
        Some(&ReleaseScenario {
            name: "test".to_owned(),
            base: ReleaseBase::Ref("origin/main".to_owned()),
            recipient: "staging".to_owned(),
            trials: 3,
            time: Duration::from_secs(6 * 60 * 60),
            changes: Some(ChangesCommand {
                command: "./tools/approved".to_owned(),
                variables: vec!["LIST_TOKEN".to_owned()],
            }),
            checked_by: Scenario::new(prepare, checks, true, variables).unwrap(),
        })
    );
    let checks = vec![step("tests", "make test", None)];
    assert_eq!(
        file.named("release"),
        Some(&ReleaseScenario {
            name: "release".to_owned(),
            base: ReleaseBase::Tag("v*".to_owned()),
            recipient: "release".to_owned(),
            trials: 25,
            time: Duration::from_secs(2 * 60 * 60),
            changes: None,
            checked_by: Scenario::new(Vec::new(), checks, false, BTreeSet::new()).unwrap(),
        })
    );
    assert_eq!(file.named("tests"), None);
}

#[test]
fn a_file_that_nothing_can_be_checked_by_is_refused_with_the_rule() {
    let with = |old: &str, new: &str| {
        assert!(LEAST.contains(old), "{old}");
        LEAST.replacen(old, new, 1)
    };
    for (text, rule) in [
        (String::new(), "candidates is required"),
        (with("recipient", "receiver"), "unknown field `receiver`"),
        (
            format!("{LEAST}{LEAST}"),
            "two candidates are named 'release'",
        ),
        (with("\"release\"", "\"-f\""), "'-f' is no name"),
        (with("\"release\"", "\"\""), "'' is no name"),
        (
            with("base_tag = \"v*\"\n", ""),
            "either a base or a base_tag",
        ),
        (
            with("base_tag", "base = \"main\"\nbase_tag"),
            "either a base or a base_tag",
        ),
        (
            with("base_tag = \"v*\"", "base = \"--all\""),
            "'--all' is no ref",
        ),
        (
            with("\"v*\"", "\"v* w*\""),
            "'v* w*' is no pattern for tags",
        ),
        (
            with("recipient = \"release\"", "recipient = \" \""),
            "recipient ' '",
        ),
        (
            with("recipient", "trials = 0\nrecipient"),
            "trials is 1 at least",
        ),
        (
            with("recipient", "timeout = \"0s\"\nrecipient"),
            "timeout '0s' is a duration above zero",
        ),
        (
            format!("{LEAST}timeout = \"long\"\n"),
            "the timeout of 'tests' 'long' is a duration above zero",
        ),
        (with("make test", " "), "something to run"),
        (with("\"tests\"", "\"a\\nb\""), "a name of one line"),
        (
            with(
                "command = \"make test\"",
                "extension = \"audit\"\nsettings = {}",
            ),
            "the check 'tests' names an extension",
        ),
        (
            with("recipient", "variables = [\"A-B\"]\nrecipient"),
            "the variable 'A-B'",
        ),
        (
            format!("{LEAST}[candidates.changes]\ncommand = \"\"\n"),
            "something to run",
        ),
        (
            with("[[candidates.checks]]", "[[candidates.prepare]]"),
            "no check is named",
        ),
    ] {
        let refused = ReleaseFile::parse(&text).unwrap_err().to_string();
        assert!(refused.contains(rule), "{refused}\n{text}");
    }
}
