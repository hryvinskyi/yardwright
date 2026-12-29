//! What is asked of a machine under the seal and what it answers, as both travel.

use serde_json::{json, to_value};

use super::commands::{CommandsAnswer, CommandsClosed, CommandsWant};
use super::machine_ask::{MachineAnswer, MachineAsk};

#[test]
fn an_ask_names_what_it_is_about_beside_what_is_wanted_of_it() {
    let read = MachineAsk::Commands(CommandsWant::Read { gives_up: None });
    let told = json!({ "about": "commands", "want": "read" });
    assert_eq!(to_value(&read).unwrap(), told);
    assert_eq!(serde_json::from_value::<MachineAsk>(told).unwrap(), read);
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
        (MachineAnswer::NotUnderstood, json!("not_understood")),
    ] {
        assert_eq!(to_value(&answer).unwrap(), told);
        assert_eq!(
            serde_json::from_value::<MachineAnswer>(told).unwrap(),
            answer
        );
    }
}
