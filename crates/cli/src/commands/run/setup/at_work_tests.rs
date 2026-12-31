use serde_json::{Value, json};

use yw_domain::run::setup::RunRole;
use yw_run_local::RunFile;

use super::*;

const CAREFUL: &str = "[run.profiles.careful.implementer_profile]\nenvironment = { REGION = 'eu' }\n\
                       [run.profiles.careful.reviewer_profile]\nenvironment = { DEPTH = '3' }\n";
/// It leaves the work to the usual agent.
const OPEN: &str = "[run.profiles.open]\nreviewer = 'beta'\n";

/// A file whose usual implementer has a variable, with these `profiles`.
fn file(profiles: &str) -> RunFile {
    let usual = "[run.implementer_profile]\nenvironment = { LOG_LEVEL = 'debug' }\n";
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'make'\n";
    RunFile::parse(&format!("{usual}{profiles}{checks}")).unwrap()
}

/// What stops a file with the profiles `careful` and `open` from having those of `after`, asked for as
/// `wanted`, while `runs` are unfinished: each with the variables it began with.
fn refused(runs: BTreeMap<RunKey, HeldByRun>, after: &str, wanted: &Value) -> Option<FieldRefused> {
    let wanted = json!({
        "implementer": null, "reviewer": null, "profiles": wanted, "pipeline": null, "base": null,
        "branch_prefix": null,
        "pull_request": {"describe": false, "draft": false, "template": "none", "own_template": null},
    });
    let change = GivenChange {
        before: file(&format!("{CAREFUL}{OPEN}")).gives(),
        after: file(after).gives(),
    };
    let runs = AtWork {
        holding: runs,
        ..AtWork::default()
    };
    let wanted = serde_json::from_value(wanted).unwrap();
    runs.keep_what_they_hold(&change, &wanted).err()
}

/// What a run holds that began with this profile of that file, or with none.
fn begun(profile: Option<&str>) -> HeldByRun {
    let file = file(&format!("{CAREFUL}{OPEN}"));
    let settings = profile.map(|name| file.with(&name.parse().unwrap()).unwrap());
    settings.unwrap_or(file.settings).held(true)
}

#[test]
fn a_change_that_takes_a_variable_from_an_unfinished_run_is_refused_where_it_was_typed() {
    let profile = |name: &str, was: &str, implementer: Value| json!({"name": name, "was": was, "implementer": implementer, "reviewer": "kept"});
    let kept = |name: &str, was: &str, role: &str| profile(name, was, json!(role));
    let agent = json!({"agent": {"program": "beta", "model": null, "effort": null}});
    let left = CAREFUL.replace(
        "[run.profiles.careful.implementer_profile]\nenvironment = { REGION = 'eu' }\n",
        "",
    );
    let named = format!("{CAREFUL}{OPEN}implementer = 'beta'\n");
    let renamed = format!("{}{OPEN}", CAREFUL.replace("careful", "thorough"));
    let careful = Some("careful");
    let open = kept("open", "open", "left");
    for (run, after, wanted, field) in [
        (careful, OPEN, json!([open]), Some("profiles")),
        (
            careful,
            renamed.as_str(),
            json!([open, kept("thorough", "careful", "kept")]),
            Some("profiles.1.name"),
        ),
        // Another profile has the name now, and the run would find that one.
        (
            careful,
            &OPEN.replace("open", "careful"),
            json!([kept("careful", "open", "left")]),
            Some("profiles.0.name"),
        ),
        (
            careful,
            &format!("{left}{OPEN}"),
            json!([kept("careful", "careful", "left"), open]),
            Some("profiles.0.implementer"),
        ),
        // These two had the variable of the usual agent, which goes on having it.
        (
            Some("open"),
            &named,
            json!([
                kept("careful", "careful", "kept"),
                profile("open", "open", agent)
            ]),
            Some("profiles.1.implementer"),
        ),
        (
            Some("open"),
            CAREFUL,
            json!([kept("careful", "careful", "kept")]),
            Some("profiles"),
        ),
        (None, "", json!([]), None),
    ] {
        let run = BTreeMap::from([("r-1".parse().unwrap(), begun(run))]);
        let refused = refused(run, after, &wanted);
        let refused = refused.as_ref().map(|refused| refused.field.as_str());
        assert_eq!(refused, field, "{wanted}");
    }
    // It began before the profile had any.
    let began_before = BTreeMap::from([("r-1".parse().unwrap(), HeldByRun::new())]);
    assert_eq!(refused(began_before, OPEN, &json!([open])), None);
}

#[test]
fn every_run_that_holds_a_variable_of_a_profile_is_named_and_the_variable_is_not() {
    let of = |role: RunRole| {
        let mut held = begun(Some("careful"));
        held.retain(|agent, _| agent.role == role);
        held
    };
    let runs = BTreeMap::from([
        ("r-1".parse().unwrap(), of(RunRole::Implementer)),
        ("r-2".parse().unwrap(), of(RunRole::Reviewer)),
    ]);
    let why = refused(runs, "", &json!([])).unwrap().why;
    assert!(why.contains("r-1") && why.contains("r-2"), "{why}");
    assert!(!why.contains("REGION") && !why.contains("DEPTH"), "{why}");
    // Not every machine has the form, and every one has the file.
    assert!(why.contains(".git/yw/run.toml"), "{why}");
}
