//! What is asked of a machine under the seal and what it answers, as both travel.

use serde_json::{json, to_value};

use super::agents::ProfileName;
use super::commands::{CommandsAnswer, CommandsClosed, CommandsWant};
use super::machine_ask::{MachineAnswer, MachineAsk};
use super::machine_check::{CheckedPart, MachineCheck, MachinePart, PartStanding};
use super::machine_project::{ProjectAnswer, ProjectClosed};
use super::setup::RunRole;
use super::tools::{AgentPlace, ToolsAnswer, ToolsClosed};
use crate::item::SendingKey;
use crate::worktree::settings::{PoolAnswer, PoolClosed};

/// What a machine finds whose settings do not fit, with parts of each shape.
fn looked_over() -> MachineCheck {
    let agent = MachinePart::Agent {
        agent: AgentPlace {
            profile: Some(ProfileName::parse("quick").unwrap()),
            role: RunRole::Reviewer,
        },
        program: Some("Some Agent".to_owned()),
    };
    let git = MachinePart::Program {
        name: "git".to_owned(),
    };
    let settings = CheckedPart {
        why: Some("Name a check.".to_owned()),
        ..CheckedPart::of(MachinePart::Settings, PartStanding::Amiss)
    };
    let checks = MachinePart::Checks { count: 2 };
    MachineCheck {
        parts: vec![
            settings,
            CheckedPart::of(git, PartStanding::Fit),
            CheckedPart::of(agent, PartStanding::Fit),
            CheckedPart::of(checks, PartStanding::Unseen),
        ],
    }
}

#[test]
fn an_ask_names_what_it_is_about_beside_what_is_wanted_of_it() {
    let read = MachineAsk::Commands(CommandsWant::Read { gives_up: None });
    let told = json!({ "about": "commands", "want": "read" });
    assert_eq!(to_value(&read).unwrap(), told);
    assert_eq!(serde_json::from_value::<MachineAsk>(told).unwrap(), read);
    let check = json!({ "about": "check" });
    assert_eq!(to_value(MachineAsk::Check).unwrap(), check);
    assert_eq!(
        serde_json::from_value::<MachineAsk>(check).unwrap(),
        MachineAsk::Check
    );
    for unread in [
        json!({ "about": "weather", "want": "read" }),
        json!({ "want": "read" }),
        json!({ "about": "commands", "want": "read", "loudly": true }),
    ] {
        let read = serde_json::from_value::<MachineAsk>(unread.clone());
        assert!(read.is_err(), "{unread}");
    }
}

#[test]
fn an_answer_names_what_it_is_about_or_says_that_the_ask_was_not_understood() {
    let closed = CommandsAnswer::Closed(CommandsClosed::NoFile);
    for (answer, told) in [
        (
            MachineAnswer::Commands(closed),
            json!({ "commands": { "closed": "no_file" } }),
        ),
        (
            MachineAnswer::Pool(PoolAnswer::Closed(PoolClosed::Unusable)),
            json!({ "pool": { "closed": "unusable" } }),
        ),
        (
            MachineAnswer::Tools(ToolsAnswer::Closed(ToolsClosed::NoFile)),
            json!({ "tools": { "closed": "no_file" } }),
        ),
        (
            MachineAnswer::Project(ProjectAnswer::Closed(ProjectClosed::NoLook)),
            json!({ "project": { "closed": "no_look" } }),
        ),
        (
            MachineAnswer::Check(looked_over()),
            json!({ "check": { "parts": [
                { "part": "settings", "standing": "amiss", "why": "Name a check." },
                { "part": "program", "name": "git", "standing": "fit" },
                {
                    "part": "agent", "agent": { "profile": "quick", "role": "reviewer" },
                    "program": "Some Agent", "standing": "fit",
                },
                { "part": "checks", "count": 2, "standing": "unseen" },
            ] } }),
        ),
        (MachineAnswer::NotUnderstood, json!("not_understood")),
    ] {
        assert_eq!(to_value(&answer).unwrap(), told);
        assert_eq!(
            serde_json::from_value::<MachineAnswer>(told).unwrap(),
            answer
        );
    }
}

#[test]
fn an_ask_says_which_change_it_wants_made_and_which_it_waits_for_no_more() {
    let digest = "0".repeat(64);
    let pool = json!({
        "count": 1, "prepare": "true", "reset": "true", "idle": null, "idle_after": null,
        "root": null, "prefix": null, "base": null,
    });
    let tools = json!({ "servers": null, "agents": [] });
    for (about, wanted) in [
        ("commands", json!({})),
        ("pool", pool),
        ("tools", tools),
        ("project", json!({})),
        ("pipelines", json!({ "text": "" })),
    ] {
        let read = json!({ "about": about, "want": "read" });
        let given_up = json!({ "about": about, "want": "read", "gives_up": "k-1" });
        let mut change = json!({
            "about": about, "want": "change", "key": "k-2", "seen": digest, "wanted": wanted,
        });
        if about == "pipelines" {
            change["name"] = json!("sorted");
        }
        let keys = [read, given_up, change].map(|ask| {
            let ask: MachineAsk = serde_json::from_value(ask).unwrap();
            let text = |key: Option<&SendingKey>| key.map(ToString::to_string);
            (text(ask.gives_up()), text(ask.change()))
        });
        let [first, second] = ["k-1", "k-2"].map(|key| Some(key.to_owned()));
        assert_eq!(
            keys,
            [(None, None), (first, None), (None, second)],
            "{about}"
        );
    }
}
