use super::*;

#[test]
fn command_names_can_repeat_across_stages() {
    let text = format!(
        "{CHECK}[[run.prepare]]\nname = \"tests\"\ncommand = \"make deps\"\n\
         [[run.before_push]]\nname = \"tests\"\ncommand = \"verify-evidence\"\n"
    );
    assert!(RunSettings::parse(&text).is_ok());
}

#[test]
fn repeated_names_are_refused_within_preparation() {
    let command = "[[run.prepare]]\nname = \"deps\"\ncommand = \"make deps\"\n";
    let result = RunSettings::parse(&format!("{CHECK}{command}{command}"));
    assert_eq!(result, Err(SettingsError::SameName("deps".to_owned())));
}

#[test]
fn a_blank_name_is_refused_in_before_push() {
    let result = RunSettings::parse(&format!(
        "{CHECK}[[run.before_push]]\nname = \" \"\ncommand = \"verify-evidence\"\n"
    ));
    assert_eq!(result, Err(SettingsError::EmptyCheck));
}
