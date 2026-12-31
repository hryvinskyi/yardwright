use super::*;

/// What a comparison is made from with one program, which says this of its version.
fn with(version: &str) -> Inputs {
    let sum = || Sum::of(["the same"]);
    Inputs {
        file: sum(),
        shared: sum(),
        set: sum(),
        tasks: BTreeMap::new(),
        configurations: BTreeMap::new(),
        rules: RULES,
        yw: "1.0.0".to_owned(),
        git: "2.50.0".to_owned(),
        system: "an example".to_owned(),
        programs: BTreeMap::from([("Agent One".to_owned(), version.to_owned())]),
    }
}

#[test]
fn a_program_that_does_not_answer_is_not_taken_for_another_version_of_it() {
    let code = |result: Result<(), Failure>| result.err().map(|failure| failure.code);
    let changed = Some("comparison_inputs_changed".into());
    let began = with("1.2.3");
    assert_eq!(code(same(&began, &with("1.2.4"))), changed);
    assert_eq!(code(unchanged(&began, &with(UNKNOWN))), None);
    let silent = Some("program_silent".into());
    assert_eq!(code(same(&began, &with(UNKNOWN))), silent);
}
