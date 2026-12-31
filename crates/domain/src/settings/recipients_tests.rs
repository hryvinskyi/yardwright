//! Who may approve and publish what goes to a recipient.

use super::*;
use crate::hot_rule::HotRuleRegistry;
use crate::settings::{ProjectSettings, SettingsError};
use crate::testing::{document, settings};

fn name(text: &str) -> RecipientName {
    RecipientName::parse(text).unwrap()
}

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

fn refusal(json: &str) -> String {
    let refused = ProjectSettings::parse(&document(json), &HotRuleRegistry::standard());
    let Err(SettingsError::Recipients(error)) = refused else {
        panic!("{json}: {refused:?}");
    };
    error.to_string()
}

#[test]
fn a_project_that_names_no_recipient_lets_admins_approve_and_any_person_publish() {
    let settings = settings("{}");
    let rule = settings.recipients().rule_for(&name("anywhere")).unwrap();
    let may = |role| {
        (
            rule.may_approve(&handle("alice"), role),
            rule.may_publish(&handle("alice"), role),
        )
    };
    assert_eq!(may(Role::Admin), (true, true));
    assert_eq!(may(Role::Member), (false, true));
    assert_eq!(may(Role::Importer), (false, false));
    assert!(!rule.asks_a_second_person());
}

#[test]
fn a_named_recipient_is_for_those_its_rule_names_whatever_their_role() {
    let settings = settings(
        r#"{"recipients":[
            {"name":"production","approvers":["alice"],"publishers":["bob"],"second_person":true},
            {"name":"test shop","approvers":["bob"]}]}"#,
    );
    let rule = |to: &str| settings.recipients().rule_for(&name(to)).unwrap();
    let production = rule("production");
    assert!(production.may_approve(&handle("alice"), Role::Member));
    assert!(!production.may_approve(&handle("alice"), Role::Importer));
    assert!(!production.may_approve(&handle("carol"), Role::Admin));
    assert!(production.may_publish(&handle("bob"), Role::Member));
    assert!(!production.may_publish(&handle("bob"), Role::Importer));
    assert!(!production.may_publish(&handle("carol"), Role::Admin));
    assert!(production.asks_a_second_person());
    assert!(rule("test shop").may_publish(&handle("carol"), Role::Member));

    let again = ProjectSettings::parse(&settings.to_document(), &HotRuleRegistry::standard());
    assert_eq!(again.unwrap(), settings);
}

#[test]
fn a_recipient_in_use_is_told_from_another_spelling_of_it_while_the_project_names_none() {
    let in_use = [name("Production"), name("test shop")];
    let known = |json: &str, text: &str| {
        let settings = settings(json);
        let recipients = settings.recipients();
        recipients.written_otherwise(&name(text), &in_use).cloned()
    };
    assert_eq!(known("{}", "production"), Some(name("Production")));
    assert_eq!(known("{}", "Production"), None);
    assert_eq!(known("{}", "staging"), None);
    let named = r#"{"recipients":[{"name":"production","approvers":["alice"]}]}"#;
    assert_eq!(known(named, "production"), None);
}

#[test]
fn a_recipient_that_is_not_named_is_not_served_once_one_is() {
    let settings = settings(
        r#"{"recipients":[{"name":"production","approvers":["alice"]},
                          {"name":"test shop","approvers":["alice"]}]}"#,
    );
    let unknown = settings.recipients().rule_for(&name("Production"));
    assert_eq!(
        unknown.unwrap_err().to_string(),
        "the project's settings name no recipient 'Production'; they name 'production', 'test shop'"
    );
}

#[test]
fn recipients_that_leave_open_who_decides_are_refused() {
    let hundred = "n".repeat(100);
    settings(&format!(
        r#"{{"recipients":[{{"name":"{hundred}","approvers":["alice"]}}]}}"#
    ));
    for (recipients, message) in [
        (
            r#"{"name":" shop","approvers":["alice"]}"#.to_owned(),
            "recipient 1: ' shop' is no name: 1 to 100 characters on one line".to_owned(),
        ),
        (
            format!(r#"{{"name":"{hundred}n","approvers":["alice"]}}"#),
            format!("recipient 1: '{hundred}n' is no name: 1 to 100 characters on one line"),
        ),
        (
            r#"{"name":"sho\u200bp","approvers":["alice"]}"#.to_owned(),
            "recipient 1: 'sho\u{200b}p' is no name: 1 to 100 characters on one line".to_owned(),
        ),
        (
            r#"{"name":"test shop","approvers":["alice"]},{"name":"Test  Shop","approvers":["bob"]}"#
                .to_owned(),
            "recipients: 'test shop' and 'Test  Shop' read the same".to_owned(),
        ),
        (
            r#"{"name":"shop"}"#.to_owned(),
            "recipient 'shop': approvers names nobody".to_owned(),
        ),
        (
            r#"{"name":"shop","approvers":["alice"],"publishers":[]}"#.to_owned(),
            "recipient 'shop': publishers names nobody; without the key any person of the project \
             publishes"
                .to_owned(),
        ),
        (
            r#"{"name":"shop","approvers":["Not A Handle"]}"#.to_owned(),
            "recipient 'shop': 'Not A Handle' is not a member's handle".to_owned(),
        ),
    ] {
        assert_eq!(refusal(&format!(r#"{{"recipients":[{recipients}]}}"#)), message);
    }
}
