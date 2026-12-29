use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, TryLockError};
use std::process::Command;

use serde_json::json;
use yw_client::ClientOptions;
use yw_domain::item::SendingKey;
use yw_domain::run::commands::{CommandsAnswer, CommandsRefusal};
use yw_domain::run::setup::{SetupAnswer, SetupRefusal};
use yw_domain::run::tools::{ToolsAnswer, ToolsRefusal, UnfinishedAgents};
use yw_run::RunKey;

use super::super::{AtWork, OpenRuns, Setups};
use crate::context::Context;
use crate::output::Printer;

/// Whether some process has the turn at `settings` now.
fn is_taken(settings: &std::path::Path) -> bool {
    let lock = File::options()
        .write(true)
        .open(settings.with_file_name("run.toml.lock"));
    lock.is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

#[test]
fn the_runs_in_the_way_of_a_change_are_looked_for_once_no_run_can_begin_any_more() {
    let checkout = tempfile::tempdir().unwrap();
    let made = Command::new("git")
        .args(["init", "-q"])
        .arg(checkout.path())
        .status();
    assert!(made.unwrap().success());
    let settings = checkout.path().join(".git/yw/run.toml");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let says = "[run]\nbase = 'main'\n[[run.checks]]\nname = 'tests'\ncommand = 'make'\n";
    fs::write(&settings, says).unwrap();
    let printer = Printer::new(false, false);
    let options = ClientOptions::default();
    let cwd = checkout.path().to_owned();
    let setups = Setups::here(&Context::new(HashMap::new(), cwd, printer, options)).unwrap();
    let key = SendingKey::parse("change-1").unwrap();
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let looked = Cell::new(false);

    let SetupAnswer::Stands(standing) = setups.read(&AtWork::default()) else {
        panic!("the settings cannot be read");
    };
    let wanted = json!({
        "implementer": null, "reviewer": null, "profiles": [], "pipeline": null, "base": null,
        "branch_prefix": null,
        "pull_request": {"describe": false, "draft": true, "template": "none", "own_template": null},
    });
    let wanted = serde_json::from_value(wanted).unwrap();
    let told = setups.change(&key, &standing.digest, &wanted, || {
        looked.set(is_taken(&settings));
        AtWork {
            led_by_an_older_yw: BTreeSet::from([run.clone()]),
            ..AtWork::default()
        }
    });
    let SetupAnswer::Refused(SetupRefusal::RunsAtWork { runs, .. }) = told.answer else {
        panic!("{:?}", told.answer);
    };
    assert_eq!(runs, BTreeSet::from([run.clone()]));
    assert!(looked.take(), "the agents");

    let CommandsAnswer::Stands(standing) = setups.commands() else {
        panic!("the commands cannot be read");
    };
    let wanted = json!({"checks": [{"was": 0, "name": "tests", "command": "true"}]});
    let wanted = serde_json::from_value(wanted).unwrap();
    let despite = BTreeSet::new();
    let told = setups.change_commands(&key, &standing.digest, &wanted, &despite, || {
        looked.set(is_taken(&settings));
        OpenRuns {
            began_with: BTreeMap::from([(run.clone(), None)]),
            ..OpenRuns::default()
        }
    });
    let CommandsAnswer::Refused(CommandsRefusal::RunsAtWork(runs)) = told.answer else {
        panic!("{:?}", told.answer);
    };
    assert_eq!(runs.all().keys().collect::<Vec<_>>(), [&run]);
    assert!(looked.take(), "the commands");

    let ToolsAnswer::Stands(standing) = setups.tools().answer else {
        panic!("what agents are given cannot be read");
    };
    let server = json!({"program": {"command": "./bin/tracker-tools", "arguments": []}});
    let wanted = json!({
        "servers": [{"was": null, "name": "tracker", "is": server}], "agents": [],
    });
    let wanted = serde_json::from_value(wanted).unwrap();
    let told = setups.change_tools(&key, &standing.digest, &wanted, &despite, || {
        looked.set(is_taken(&settings));
        OpenRuns {
            agents: UnfinishedAgents {
                led_by_an_older_yw: BTreeSet::from([run.clone()]),
                ..UnfinishedAgents::default()
            },
            ..OpenRuns::default()
        }
    });
    let ToolsAnswer::Refused(ToolsRefusal::RunsAtWork(runs)) = told.answer else {
        panic!("{:?}", told.answer);
    };
    assert_eq!(runs.all().keys().collect::<Vec<_>>(), [&run]);
    assert!(looked.take(), "what agents are given");
    assert_eq!(fs::read_to_string(&settings).unwrap(), says);
}
