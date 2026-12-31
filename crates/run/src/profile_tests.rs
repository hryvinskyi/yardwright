use super::*;

#[test]
fn the_options_of_an_older_yw_are_read_and_those_that_give_nothing_new_look_the_same() {
    let older = r#"{"model":"example-1","reasoning_effort":null,"timeout":null}"#;
    let profile: AgentProfile = serde_json::from_str(older).unwrap();
    let expected = AgentProfile {
        model: Some("example-1".to_owned()),
        reasoning_effort: None,
        timeout: None,
        environment: BTreeSet::new(),
        tool_servers: Vec::new(),
    };
    assert_eq!(profile, expected);
    assert_eq!(serde_json::to_string(&profile).unwrap(), older);
}
