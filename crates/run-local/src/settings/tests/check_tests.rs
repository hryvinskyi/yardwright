use yw_extension::{ExtensionId, Setting, Settings};

use super::*;

fn licences(says: &str) -> String {
    format!("[[run.checks]]\nname = \"licences\"\n{says}\n")
}

#[test]
fn a_check_has_one_judge_and_only_a_program_that_is_plugged_in_has_settings() {
    let name = || "licences".to_owned();
    let program = "extension = \"example.licences\"";
    for (says, wanted) in [
        (String::new(), SettingsError::HowJudged(name())),
        (
            format!("command = \"true\"\n{program}"),
            SettingsError::HowJudged(name()),
        ),
        (
            "command = \"true\"\nsettings = {}".to_owned(),
            SettingsError::SettingsOfCommand(name()),
        ),
    ] {
        assert_eq!(parsed(&licences(&says)), Err(wanted), "{says}");
    }
    let refused = parsed(&licences("extension = \"licences\"")).unwrap_err();
    assert!(
        matches!(&refused, SettingsError::ExtensionId { check, .. } if *check == name()),
        "{refused}"
    );
    let twice = format!("{}{}", licences(program), licences("command = \"true\""));
    assert_eq!(parsed(&twice), Err(SettingsError::SameName(name())));
}

/// An older yw reads the settings of a run back from its journal, and knows checks by a command alone.
#[test]
fn checks_by_a_command_are_kept_in_the_form_that_an_older_yw_reads() {
    let kept = serde_json::to_value(parsed(CHECK).unwrap()).unwrap();
    let wanted = serde_json::json!([{ "name": "tests", "command": "cargo test" }]);
    assert_eq!(kept["checks"], wanted);
    assert!(kept.get("extensions").is_none());
}

#[test]
fn a_check_by_a_program_is_read_back_from_the_journal_as_the_file_said() {
    let settings = parsed(&format!(
        "{}[[run.extensions]]\nmanifest = \"/opt/widgets/licences/extension.toml\"\n\
         variables = [\"LICENCES_TOKEN\"]\n",
        licences(
            "extension = \"example.licences\"\n\
             settings = { allow = [\"MIT\"], deep = true, limit = 3, list = \"short\" }"
        )
    ))
    .unwrap();
    let check = settings.checks[0].extension().unwrap();
    assert_eq!(
        check.extension,
        ExtensionId::try_from("example.licences".to_owned()).unwrap()
    );
    let wanted = [
        ("allow", Setting::Texts(vec!["MIT".to_owned()])),
        ("deep", Setting::Boolean(true)),
        ("limit", Setting::Integer(3)),
        ("list", Setting::Text("short".to_owned())),
    ];
    let wanted = wanted.map(|(name, value)| (name.to_owned(), value));
    assert_eq!(check.settings, Settings::from(wanted));
    let kept = serde_json::to_string(&settings).unwrap();
    assert_eq!(
        serde_json::from_str::<RunSettings>(&kept).unwrap(),
        settings
    );
}
