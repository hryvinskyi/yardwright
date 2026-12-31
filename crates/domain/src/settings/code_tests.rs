//! What a repository's settings say of its published code graph.

use std::collections::BTreeSet;

use crate::handle::Handle;
use crate::hot_rule::HotRuleRegistry;
use crate::settings::{CodeSettings, ProjectSettings, SettingsError};
use crate::testing::{document, settings};

fn refusal(json: &str) -> String {
    let refused = ProjectSettings::parse(&document(json), &HotRuleRegistry::standard());
    refused.unwrap_err().to_string()
}

fn again(settings: &ProjectSettings) -> ProjectSettings {
    ProjectSettings::parse(&settings.to_document(), &HotRuleRegistry::standard()).unwrap()
}

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

#[test]
fn a_repository_says_who_reads_its_graph_and_what_is_kept_of_it_in_either_layout() {
    let code = r#""code":{"readers":["bob","alice"],"texts":true,"keep":3,"branch":"trunk"}"#;
    let one = settings(&format!("{{{code}}}"));
    let listed = settings(&format!(
        r#"{{"repos":[{{"id":"api","remote":"example.com/acme/api",{code}}},
                      {{"id":"web","remote":"example.com/acme/web"}}]}}"#
    ));
    for read in [&one, &listed] {
        let code = &read.repos()[0].code;
        assert_eq!(
            code.readers,
            Some(BTreeSet::from([handle("alice"), handle("bob")]))
        );
        assert!(code.texts);
        assert_eq!(code.keep, 3);
        assert_eq!(code.branch.as_ref().unwrap().as_str(), "trunk");
        assert_eq!(again(read), *read);
    }
    assert_eq!(listed.repos()[1].code, CodeSettings::default());
    assert_eq!(listed.to_document().repos[1].code, None);
}

#[test]
fn a_graph_is_read_by_every_member_until_the_settings_name_its_readers() {
    let reads = |json: &str| {
        let read = again(&settings(json));
        read.repos()[0].code.is_read_by(&handle("alice"))
    };
    assert!(reads("{}"));
    assert!(reads(r#"{"code":{"texts":true}}"#));
    assert!(reads(r#"{"code":{"readers":["alice"]}}"#));
    assert!(!reads(r#"{"code":{"readers":["bob"]}}"#));
    assert!(!reads(r#"{"code":{"readers":[]}}"#));
}

#[test]
fn a_reader_a_branch_and_a_number_that_are_none_are_refused_by_name() {
    assert_eq!(
        refusal(r#"{"code":{"readers":["Alice"]}}"#),
        "code of repository 'default': reader 'Alice' is not a member's handle"
    );
    let branch = refusal(r#"{"code":{"branch":"a..b"}}"#);
    assert!(
        branch.starts_with("code of repository 'default': branch:"),
        "{branch}"
    );
    for keep in [0, 51] {
        assert_eq!(
            refusal(&format!(r#"{{"code":{{"keep":{keep}}}}}"#)),
            "code of repository 'default': keep is between 1 and 50"
        );
    }
    for keep in [1, 50] {
        let read = settings(&format!(r#"{{"code":{{"keep":{keep}}}}}"#));
        assert_eq!(read.repos()[0].code.keep, keep);
    }
}

#[test]
fn a_top_level_graph_beside_listed_repositories_is_refused() {
    let mixed = document(
        r#"{"code":{"texts":true},"repos":[{"id":"api","remote":"example.com/acme/api"}]}"#,
    );
    assert_eq!(
        ProjectSettings::parse(&mixed, &HotRuleRegistry::standard()),
        Err(SettingsError::MixedLayout)
    );
}

#[test]
fn without_code_everything_else_stays() {
    let whole = settings(
        r#"{"stale_after":"2h","pr_status":{"enabled":true},"code":{"readers":["alice"]}}"#,
    );
    let older = whole.without_code();
    let mut expected = whole.to_document();
    assert!(expected.code.take().is_some());
    assert_eq!(older.to_document(), expected);
}
