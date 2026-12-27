//! What names an agent, and how many profiles a machine names.

use std::collections::BTreeMap;

use super::RunReason;
use super::agents::{
    AgentChoice, AgentProgramName, AgentProgramNameError, AgentWord, AgentWordError, ProfileName,
    Profiles, ProfilesError,
};

fn name(text: &str) -> ProfileName {
    ProfileName::parse(text).unwrap()
}

#[test]
fn what_names_an_agent_is_no_option_of_a_command_and_no_other_text() {
    for word in ["large", "example-large-5-6", "example/large:latest", "9"] {
        assert!(AgentWord::parse(word).is_ok(), "{word}");
    }
    for word in ["", "--model", "a b", "a\nb", "a;b", &"a".repeat(201)] {
        assert_eq!(AgentWord::parse(word), Err(AgentWordError), "{word}");
    }
}

#[test]
fn a_program_is_named_by_one_line_that_is_shown_as_it_is() {
    assert_eq!(
        AgentProgramName::parse(" Some Agent ").unwrap().as_str(),
        "Some Agent"
    );
    for text in ["", " ", "two\nlines", "a\u{202e}b", &"a".repeat(41)] {
        let refused = AgentProgramName::parse(text);
        assert_eq!(refused, Err(AgentProgramNameError), "{text:?}");
    }
}

#[test]
fn a_machine_names_20_profiles_at_most_also_when_it_is_read() {
    let unready = AgentChoice::Unready(RunReason::parse("none is installed").unwrap());
    let named = |count: usize| -> BTreeMap<ProfileName, AgentChoice> {
        (0..count)
            .map(|number| (name(&format!("p{number}")), unready.clone()))
            .collect()
    };
    assert!(Profiles::new(named(20)).is_ok());
    assert_eq!(Profiles::new(named(21)), Err(ProfilesError));
    let written = serde_json::to_string(&named(21)).unwrap();
    assert!(serde_json::from_str::<Profiles>(&written).is_err());
}
