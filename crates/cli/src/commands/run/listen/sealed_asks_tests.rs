use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::json;

use yw_client::ClientOptions;
use yw_client::sealing::Seal;
use yw_domain::item::SendingKey;
use yw_domain::run::commands::{
    AllowedCommands, CommandsAnswer, CommandsClosed, CommandsPart, MachineCommands, NamedCommand,
    NamedCommands, StandingCommands, StandingPart, VariableNames,
};
use yw_domain::run::copied::{CopiedPath, CopiedPaths};
use yw_domain::run::tools::{StandingTools, ToolsAnswer, ToolsClosed};
use yw_domain::worktree::settings::{PoolAnswer, PoolClosed, PoolDefaults, PoolSays, StandingPool};

use super::super::super::setup::Setups;
use super::*;
use crate::context::Context;
use crate::output::Printer;

/// What a page with the code of `asks` reads in the answer of the machine.
fn read_on_the_page(asks: &mut SealedAsks, answer: &MachineAnswer) -> MachineAnswer {
    let checkout = CheckoutToken::parse(&"a".repeat(32)).unwrap();
    let page = Seal::new(&asks.code, &checkout).unwrap();
    let (number, _) = page.seal_ask(b"", &SystemRandom::new()).unwrap();
    let sealed = asks.answer(number, answer).unwrap();
    let body = page.open_answer(&number, sealed.as_str()).unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn sealed_asks() -> SealedAsks {
    SealedAsks::drawn(&CheckoutToken::parse(&"a".repeat(32)).unwrap()).unwrap()
}

/// `count` texts of `bytes` each, with as many characters as can be that JSON writes in two.
fn longest(count: usize, bytes: usize, first: &str) -> Vec<String> {
    let texts = 0..count;
    let text = |at| format!("{first}{at:02}");
    texts
        .map(|at| text(at) + &"\"".repeat(bytes - text(at).len()))
        .collect()
}

/// Settings that say as much as the form shows, in every list of it.
fn fullest() -> serde_json::Value {
    let commands: Vec<_> = (0..NamedCommands::MAX)
        .map(|at| {
            let name = format!("{at:02}{}", "𝕏".repeat(NamedCommand::MAX_NAME_CHARS - 2));
            let command = "\"".repeat(NamedCommand::MAX_COMMAND_BYTES);
            json!({ "name": name, "command": command })
        })
        .collect();
    let variables: Vec<_> = (0..VariableNames::MAX)
        .map(|at| format!("V{at:02}{}", "_".repeat(VariableNames::MAX_BYTES - 3)))
        .collect();
    json!({ "run": {
        "base": "main",
        "commands": longest(AllowedCommands::MAX, AllowedCommands::MAX_BYTES, "c"),
        "variables": variables,
        "copy": longest(CopiedPaths::MAX, CopiedPath::MAX_BYTES, "p"),
        "prepare": commands,
        "checks": commands,
        "before_push": commands,
        "clean_up": commands,
    } })
}

fn setups(checkout: &Path) -> Setups {
    let printer = Printer::new(false, false);
    let options = ClientOptions::default();
    let ctx = Context::new(HashMap::new(), checkout.to_owned(), printer, options);
    Setups::here(&ctx).unwrap()
}

#[test]
fn a_file_that_fills_every_list_of_the_form_is_read_on_the_page() {
    let checkout = tempfile::tempdir().unwrap();
    let settings = checkout.path().join(".git/yw/run.toml");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, toml::to_string(&fullest()).unwrap()).unwrap();
    let made: Vec<_> = (0..16)
        .map(|at| format!("{at:02}{}", "k".repeat(62)))
        .collect();
    let changes = settings.with_file_name("run.toml.changes");
    fs::write(changes, made.join("\n")).unwrap();

    let answer = MachineAnswer::Commands(setups(checkout.path()).commands());
    let told = serde_json::to_value(&answer).unwrap();
    let stands = &told["commands"]["stands"];
    for part in CommandsPart::ALL {
        assert!(stands[part.as_str()]["rows"].is_array(), "{part:?}");
    }
    assert_eq!(stands["made"], json!(made));
    assert_eq!(read_on_the_page(&mut sealed_asks(), &answer), answer);
}

#[test]
fn an_answer_that_is_too_long_to_be_passed_on_says_that_the_file_cannot_be_used() {
    let key = |at: usize| format!("{at:064}").parse().unwrap();
    let made: Vec<SendingKey> = (0..8000).map(key).collect();
    let commands = MachineAnswer::Commands(CommandsAnswer::Stands(Box::new(StandingCommands {
        says: MachineCommands {
            prepare: StandingPart::InFile,
            checks: StandingPart::InFile,
            before_push: StandingPart::InFile,
            clean_up: StandingPart::InFile,
            commands: StandingPart::InFile,
            variables: StandingPart::InFile,
            copy: StandingPart::InFile,
        },
        digest: "0".repeat(64).parse().unwrap(),
        made: made.clone(),
    })));
    let pool = MachineAnswer::Pool(PoolAnswer::Stands(Box::new(StandingPool {
        says: PoolSays::None,
        defaults: PoolDefaults::with_root(None),
        digest: "0".repeat(64).parse().unwrap(),
        made: made.clone(),
        worktrees: None,
        left_in: None,
    })));
    let tools = MachineAnswer::Tools(ToolsAnswer::Stands(Box::new(StandingTools {
        servers: StandingPart::InFile,
        agents: vec![],
        digest: "0".repeat(64).parse().unwrap(),
        made,
    })));
    let closed = CommandsAnswer::Closed(CommandsClosed::Unusable);
    for (answer, closed) in [
        (commands, MachineAnswer::Commands(closed)),
        (
            pool,
            MachineAnswer::Pool(PoolAnswer::Closed(PoolClosed::Unusable)),
        ),
        (
            tools,
            MachineAnswer::Tools(ToolsAnswer::Closed(ToolsClosed::Unusable)),
        ),
    ] {
        assert_eq!(read_on_the_page(&mut sealed_asks(), &answer), closed);
    }
}
