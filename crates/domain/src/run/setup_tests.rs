//! What a person can want of the setup of a machine.

use serde_json::json;

use super::RunReason;
use super::setup::*;
use super::starts::{OfferedPulls, Starts};
use super::tree_files::TreeFiles;
use crate::item::SendingKey;

fn agent(program: &str, model: Option<&str>) -> AgentDraft {
    AgentDraft {
        program: Some(program.to_owned()),
        model: model.map(str::to_owned),
        effort: None,
    }
}

fn profile(name: &str) -> ProfileDraft {
    ProfileDraft {
        name: name.to_owned(),
        was: Some(name.to_owned()),
        implementer: RoleDraft::Kept,
        reviewer: RoleDraft::Left,
    }
}

/// One that holds together.
fn draft() -> SetupDraft {
    SetupDraft {
        implementer: Some(agent("some-agent", Some("opus"))),
        reviewer: None,
        profiles: vec![profile("careful"), profile("quick")],
        pipeline: Some("feature".to_owned()),
        base: Some("release/2".to_owned()),
        branch_prefix: Some("team/agents".to_owned()),
        pull_request: PullRequestDraft {
            describe: true,
            draft: false,
            template: TemplateUse::Own,
            own_template: Some("## Why\r\n\r\n## What\r\n".to_owned()),
        },
    }
}

#[test]
fn a_field_that_cannot_be_so_on_any_machine_is_named() {
    let blank = || Some(String::new());
    let refused = |change: &dyn Fn(&mut SetupDraft)| {
        let mut draft = draft();
        change(&mut draft);
        draft.parse().unwrap_err().field.to_string()
    };
    type Break<'a> = &'a dyn Fn(&mut SetupDraft);
    let cases: [(Break, &str); 14] = [
        (
            &|it| it.implementer = Some(agent("/bin/sh", None)),
            "implementer.program",
        ),
        (
            &|it| it.reviewer = Some(agent("other-agent", Some(""))),
            "reviewer.model",
        ),
        (
            &|it| {
                it.profiles[1].reviewer = RoleDraft::Agent(AgentDraft {
                    effort: Some("very high".to_owned()),
                    ..AgentDraft::default()
                });
            },
            "profiles.1.reviewer.effort",
        ),
        (
            &|it| it.profiles[1].implementer = RoleDraft::Left,
            "profiles.1",
        ),
        (&|it| it.profiles[0].was = None, "profiles.0.implementer"),
        (
            &|it| it.profiles[0].name = "Careful!".to_owned(),
            "profiles.0.name",
        ),
        (
            &|it| it.profiles[1].name = "careful".to_owned(),
            "profiles.1.name",
        ),
        (
            &|it| it.profiles = (0..21).map(|at| profile(&format!("p{at}"))).collect(),
            "profiles",
        ),
        (&|it| it.pipeline = Some("no name".to_owned()), "pipeline"),
        (&|it| it.base = Some("--upload-pack=x".to_owned()), "base"),
        (
            &|it| it.branch_prefix = Some("agents/".to_owned()),
            "branch_prefix",
        ),
        (&|it| it.branch_prefix = blank(), "branch_prefix"),
        (
            &|it| it.pull_request.describe = false,
            "pull_request.template",
        ),
        (
            &|it| it.pull_request.own_template = blank(),
            "pull_request.own_template",
        ),
    ];
    for (change, field) in cases {
        assert_eq!(refused(change), field);
    }
}

#[test]
fn a_wanted_setup_reaches_the_machine_as_it_was_read() {
    let wanted = draft().parse().unwrap();
    let own = wanted.pull_request.own_template.as_ref();
    assert_eq!(own.map(TemplateText::as_str), Some("## Why\n\n## What"));
    let sent = serde_json::to_string(&wanted).unwrap();
    assert_eq!(serde_json::from_str::<WantedSetup>(&sent).unwrap(), wanted);
}

/// `null` leaves a thing as it is or names nothing, which a page that forgot the field did not say.
#[test]
fn a_draft_without_one_of_its_fields_is_none() {
    let mut draft = draft();
    draft.profiles[0].implementer = RoleDraft::Agent(agent("some-agent", None));
    let whole = serde_json::to_value(&draft).unwrap();
    for (object, names) in [
        (
            "",
            &["implementer", "reviewer", "profiles", "pipeline", "base"][..],
        ),
        ("", &["branch_prefix", "pull_request"]),
        ("/implementer", &["program", "model", "effort"]),
        ("/profiles/0", &["name", "was", "implementer", "reviewer"]),
        ("/profiles/0/implementer/agent", &["program", "model"]),
        ("/pull_request", &["describe", "draft", "template"]),
        ("/pull_request", &["own_template"]),
    ] {
        for name in names {
            let mut lacking = whole.clone();
            let fields = lacking.pointer_mut(object).unwrap().as_object_mut();
            assert!(fields.unwrap().remove(*name).is_some(), "{object}/{name}");
            let read = serde_json::from_value::<SetupDraft>(lacking);
            assert!(read.is_err(), "{object}/{name}");
        }
    }
    assert_eq!(serde_json::from_value::<SetupDraft>(whole).unwrap(), draft);
}

#[test]
fn a_prefix_takes_the_place_of_the_branches_it_goes_through() {
    let stems = |prefix: &str| {
        let prefix = BranchPrefix::parse(prefix).unwrap();
        prefix.stems().map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(stems("agents"), ["agents"]);
    assert_eq!(
        stems("team/agents/night"),
        ["team", "team/agents", "team/agents/night"]
    );
}

#[test]
fn a_sealed_text_is_of_its_letters_alone_and_no_longer_than_is_passed_on() {
    let longest = "A".repeat(SealedText::MAX_CHARS);
    for text in ["AZaz09-_", &longest] {
        let sealed = SealedText::parse(text).unwrap();
        assert!(sealed.as_str() == text);
    }
    assert_eq!(SealedText::parse(""), Err(SealedTextError::Empty));
    let longer = format!("{longest}A");
    assert_eq!(SealedText::parse(&longer), Err(SealedTextError::TooLong));
    for foreign in ['+', '/', '=', ' ', '\n', 'é'] {
        let read = SealedText::parse(&format!("Zm9v{foreign}Zm9v"));
        assert_eq!(read, Err(SealedTextError::Alphabet), "{foreign:?}");
    }
}

#[test]
fn a_log_shows_how_long_a_sealed_text_is_and_none_of_it() {
    let sealed = SealedText::parse("Zm9vYmFy").unwrap();
    let shown = format!("{:?}", SetupWant::Sealed { sealed });
    assert!(shown.contains('8') && !shown.contains("Zm9v"), "{shown}");
}

/// A machine whose runs work in some way.
fn standing() -> SetupAnswer {
    let agent = json!({"program": "any"});
    let standing = json!({"stands": {
        "setup": {
            "implementer": agent, "reviewer": agent, "profiles": {}, "pipeline": null,
            "base": "in_file", "branch_prefix": null,
            "pull_request": {
                "describe": false, "draft": false, "template": "none", "own_template": "absent",
            },
        },
        "digest": "a".repeat(64), "programs": [], "pipelines": {}, "described": [], "made": [],
    }});
    serde_json::from_value(standing).unwrap()
}

#[test]
fn a_machine_answers_what_it_was_asked() {
    let sealed = || SealedText::parse("Zm9v").unwrap();
    let change = SetupWant::Change {
        key: SendingKey::parse("c-1").unwrap(),
        seen: SetupDigest::parse(&"a".repeat(64)).unwrap(),
        wanted: Box::new(draft().parse().unwrap()),
    };
    let files = TreeFiles::new(Vec::new(), true).unwrap();
    let starts = SetupAnswer::Starts(Box::new(Starts {
        pulls: OfferedPulls::Unread {
            why: RunReason::parse("the forge does not answer").unwrap(),
        },
        branches: Vec::new(),
        all_branches: true,
        runs: Vec::new(),
        all_runs: true,
    }));
    let asked = [
        SetupWant::Read,
        change,
        SetupWant::Sealed { sealed: sealed() },
        SetupWant::Files { sought: None },
        SetupWant::Starts { search: None },
    ];
    for (answer, answers) in [
        (standing(), [true, true, false, false, false]),
        (
            SetupAnswer::Closed(SetupClosed::NoFile),
            [true, true, false, false, false],
        ),
        (
            SetupAnswer::Closed(SetupClosed::Unusable),
            [true, true, false, false, false],
        ),
        (
            SetupAnswer::Closed(SetupClosed::Commands),
            [false, false, true, false, false],
        ),
        (
            SetupAnswer::Refused(SetupRefusal::Linked),
            [false, true, false, false, false],
        ),
        (
            SetupAnswer::Sealed(sealed()),
            [false, false, true, false, false],
        ),
        (SetupAnswer::NotOpened, [false, false, true, false, false]),
        (
            SetupAnswer::Files(files),
            [false, false, false, true, false],
        ),
        (starts, [false, false, false, false, true]),
    ] {
        let taken = asked.each_ref().map(|want| want.is_answered_by(&answer));
        assert_eq!(
            taken, answers,
            "{answer:?} to a read, a change, a sealed, files, starts"
        );
    }
}

/// An older yw says nothing of either.
#[test]
fn an_agent_is_told_to_have_variables_and_tool_servers_only_where_it_has_them() {
    for told in [
        json!({"program": "any", "is_timed": false, "has_variables": true}),
        json!({"program": "any", "is_timed": false, "has_tool_servers": true}),
        json!({"program": "any", "is_timed": false}),
    ] {
        let read: SetAgent = serde_json::from_value(told.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), told);
    }
}

/// An older yw tells no models, and a newer one can tell a word that names none here.
#[test]
fn what_is_told_of_the_models_of_a_program_never_makes_the_program_unreadable() {
    let read = |models: Option<Vec<String>>| {
        let mut told = json!({
            "id": "alpha", "name": "Alpha", "efforts": [], "is_explicit": false,
        });
        if let Some(models) = models {
            told["models"] = json!(models);
        }
        serde_json::from_value::<OfferedProgram>(told).unwrap()
    };
    let silent = read(None);
    assert_eq!(silent.models, []);
    let written = serde_json::to_value(&silent).unwrap();
    assert_eq!(written.get("models"), None, "{written}");

    let odd = [
        "example-model",
        "no model",
        &"a".repeat(201),
        "example-quick",
    ];
    let program = read(Some(odd.map(str::to_owned).to_vec()));
    let written = serde_json::to_value(&program).unwrap();
    assert_eq!(written["models"], json!(["example-model", "example-quick"]));
}
