use std::collections::HashMap;
use std::process::Command;

use serde_json::json;

use yw_client::ClientOptions;
use yw_domain::run::setup::ReportedModel;

use super::*;
use crate::output::Printer;

/// The runs of a machine on which the first program of `standing` reported this model.
fn reporting(standing: &StandingSetup, model: &str) -> AtWork {
    let program = standing.programs[0].name.clone();
    let model = AgentWord::parse(model).unwrap();
    AtWork {
        reported: vec![ReportedModel { program, model }],
        ..AtWork::default()
    }
}

fn standing(answer: SetupAnswer) -> StandingSetup {
    match answer {
        SetupAnswer::Stands(standing) => *standing,
        other => panic!("{other:?}"),
    }
}

/// The models that the first program is told to have.
fn models(standing: &StandingSetup) -> Vec<&str> {
    let models = standing.programs[0].models.iter();
    models.map(AgentWord::as_str).collect()
}

#[test]
fn a_model_that_a_run_reports_while_the_form_is_open_does_not_stand_in_the_way_of_saving_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut git = Command::new("git");
    let made = git.args(["init", "-q"]).arg(dir.path()).status();
    assert!(made.unwrap().success());
    fs::create_dir_all(dir.path().join(".git/yw")).unwrap();
    let says = "[run]\nbase = 'main'\n[[run.checks]]\nname = 'tests'\ncommand = 'make'\n";
    fs::write(dir.path().join(".git/yw/run.toml"), says).unwrap();
    let printer = Printer::new(false, false);
    let cwd = dir.path().to_owned();
    let ctx = Context::new(HashMap::new(), cwd, printer, ClientOptions::default());
    let setups = Setups::here(&ctx).unwrap();

    let first = standing(setups.read(&AtWork::default()));
    let opened = standing(setups.read(&reporting(&first, "example-model")));
    let since = reporting(&first, "example-quick");
    let again = standing(setups.read(&since));
    assert_eq!(models(&opened), ["example-model"]);
    assert_eq!(models(&again), ["example-quick"]);
    assert_eq!(opened.digest, again.digest);

    let wanted = json!({
        "implementer": null, "reviewer": null, "profiles": [], "pipeline": null, "base": null,
        "branch_prefix": null,
        "pull_request": {"describe": false, "draft": true, "template": "none", "own_template": null},
    });
    let wanted = serde_json::from_value(wanted).unwrap();
    let key = SendingKey::parse("change-1").unwrap();
    let saved = setups.change(&key, &opened.digest, &wanted, || since);
    let saved = standing(saved.answer);
    assert!(saved.setup.pull_request.draft);
    assert_eq!(models(&saved), ["example-quick"]);
}
