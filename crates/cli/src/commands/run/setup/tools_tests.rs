use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

use yw_client::ClientOptions;
use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{AgentPlace, HeldByAgent, HeldByRun, UnfinishedAgents, bounds};

use super::*;
use crate::context::Context;
use crate::output::Printer;

const FILE: &str = "[run]\nbase = \"main\"\n[run.implementer_profile]\nenvironment = { HERON_LEVEL = \"debug-5417\" }\n[[run.checks]]\nname = \"tests\"\ncommand = \"make\"\n";

/// A checkout whose run settings say this.
struct Checkout {
    dir: tempfile::TempDir,
    setups: Setups,
}

impl Checkout {
    fn with(says: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut git = Command::new("git");
        let made = git.args(["init", "-q"]).arg(dir.path()).status();
        assert!(made.unwrap().success());
        fs::create_dir_all(dir.path().join(".git/yw")).unwrap();
        fs::write(dir.path().join(".git/yw/run.toml"), says).unwrap();
        let printer = Printer::new(false, false);
        let cwd = dir.path().to_owned();
        let ctx = Context::new(HashMap::new(), cwd, printer, ClientOptions::default());
        let setups = Setups::here(&ctx).unwrap();
        Self { dir, setups }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join(".git/yw/run.toml")
    }

    fn stands(&self) -> StandingTools {
        match self.setups.tools().answer {
            ToolsAnswer::Stands(standing) => *standing,
            other => panic!("{other:?}"),
        }
    }

    /// What comes of a change to `wanted` by a person who read what stands, beside these `runs`.
    fn changes(&self, key: &str, wanted: Value, runs: &OpenRuns) -> Told<ToolsAnswer> {
        let wanted = serde_json::from_value(wanted).unwrap();
        let despite = runs.agents.holding.keys().cloned().collect();
        let runs = || OpenRuns {
            agents: runs.agents.clone(),
            ..OpenRuns::default()
        };
        let seen = self.stands().digest;
        self.setups
            .change_tools(&key.parse().unwrap(), &seen, &wanted, &despite, runs)
    }
}

/// The usual agent is given the program `blue-heron` as its tool server, and only this variable.
fn wanted(variables: Value) -> Value {
    let program = json!({"program": {"command": "./bin/heron-tools", "arguments": []}});
    json!({
        "servers": [{"was": null, "name": "blue-heron", "is": program}],
        "agents": [{
            "agent": {"role": "implementer"}, "environment": variables, "servers": ["blue-heron"],
        }],
    })
}

/// The runs, one of which holds the variable of the file.
fn holding(run: &str) -> OpenRuns {
    let agent = AgentPlace {
        profile: None,
        role: RunRole::Implementer,
    };
    let held = HeldByAgent {
        variables: ["HERON_LEVEL".parse().unwrap()].into(),
        servers: Vec::new(),
    };
    let agents = UnfinishedAgents {
        holding: BTreeMap::from([(run.parse().unwrap(), HeldByRun::from([(agent, held)]))]),
        ..UnfinishedAgents::default()
    };
    OpenRuns {
        agents,
        ..OpenRuns::default()
    }
}

#[test]
fn the_terminal_is_told_which_parts_changed_and_the_name_and_the_value_of_nothing() {
    let checkout = Checkout::with(FILE);
    let other = json!([{"was": null, "name": "TEAL_LEVEL", "value": "trace-8804"}]);
    let told = checkout.changes("change-1", wanted(other), &holding("r-1"));
    assert!(matches!(told.answer, ToolsAnswer::Stands(_)));
    let news = told.news.unwrap();
    let parts = "What agents are given here was changed from the browser: tool servers, variables of agents. ";
    assert!(news.starts_with(parts), "{news}");
    assert!(news.contains("in the way of r-1: "), "{news}");
    assert!(
        news.contains("once the server is back, or the variable, with a value where"),
        "{news}"
    );

    // The value is no text that a variable can hold, and the server is taken away from its agent.
    let line = json!([{"was": 0, "name": "TEAL_LEVEL", "value": "trace\n8804"}]);
    let mut gone = wanted(json!([]));
    gone["servers"] = json!([]);
    let refused = [wanted(line), gone].map(|wanted| {
        let told = checkout.changes("change-2", wanted, &OpenRuns::default());
        let ToolsAnswer::Refused(ToolsRefusal::Field(_)) = told.answer else {
            panic!("{:?}", told.answer);
        };
        told.news
    });
    let only = json!({"servers": null, "agents": [{
        "agent": {"role": "implementer"}, "servers": null,
        "environment": [{"was": 0, "name": "TEAL_LEVEL", "value": "trace-1"}],
    }]});
    let value = checkout.changes("change-3", only, &OpenRuns::default());
    let value = value.news.unwrap();
    assert!(value.contains(": variables of agents. "), "{value}");
    assert!(!value.contains("in the way of"), "{value}");

    let all = [Some(news), Some(value)].into_iter().chain(refused);
    for news in all.flatten() {
        for word in ["HERON", "TEAL", "5417", "trace", "heron"] {
            assert!(!news.contains(word), "{word}: {news}");
        }
    }
}

#[test]
fn a_change_that_is_asked_for_again_is_not_made_again() {
    let checkout = Checkout::with(FILE);
    let runs = holding("r-1");
    let made = checkout.changes("change-1", wanted(json!([])), &runs);
    assert!(made.news.is_some());
    fs::write(checkout.file(), FILE).unwrap();
    let again = checkout.changes("change-1", wanted(json!([])), &runs);
    let ToolsAnswer::Stands(standing) = again.answer else {
        panic!("{:?}", again.answer);
    };
    assert_eq!(standing.made, ["change-1".parse().unwrap()]);
    assert_eq!(again.news, None);
    assert_eq!(fs::read_to_string(checkout.file()).unwrap(), FILE);
}

#[test]
fn a_file_that_cannot_be_shown_is_closed_and_the_terminal_says_what_nothing_else_does() {
    use ToolsClosed::{NoFile, Unusable};
    let checkout = Checkout::with("[run]\nHERON_LEVEL = \"debug-5417\"\n");
    let closed = || {
        let told = checkout.setups.tools();
        match told.answer {
            ToolsAnswer::Closed(why) => (why, told.news),
            other => panic!("{other:?}"),
        }
    };
    // Whatever tells of the agents of this machine tells why too.
    assert_eq!(closed(), (Unusable, None));

    // Each agent is given so many servers that their names alone are longer than the form.
    let name = |at: usize| format!("blue-heron-{at:04}");
    let servers = (0..bounds::MAX_BYTES / 16).map(name);
    let tables = servers.clone().map(|name| {
        format!("[[run.tool_servers]]\nname = \"{name}\"\ncommand = \"./bin/heron-tools\"\n")
    });
    let tables: String = tables.collect();
    let names: Vec<_> = servers.map(|name| format!("\"{name}\"")).collect();
    let given = format!(
        "[run.implementer_profile]\ntool_servers = [{}]\n",
        names.join(", ")
    );
    let checks = "[[run.checks]]\nname = \"tests\"\ncommand = \"make\"\n";
    fs::write(checkout.file(), format!("{tables}{given}{checks}")).unwrap();
    let (why, news) = closed();
    assert_eq!(why, Unusable);
    let news = news.unwrap();
    assert!(news.contains("longer than 64 KiB"), "{news}");
    assert!(!news.contains("heron"), "{news}");

    fs::remove_file(checkout.file()).unwrap();
    assert_eq!(closed(), (NoFile, None));
}
