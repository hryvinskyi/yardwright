//! What a project says of its knowledge base.

use crate::document::{DocumentPath, DocumentRole};
use crate::hot_rule::HotRuleRegistry;
use crate::settings::{KnowledgeSettings, ProjectSettings};
use crate::testing::{document, settings};

const ROLES: &str = r#"{"knowledge":{"enabled":true,"roles":[
    {"folder":"Decisions/Drafts","role":"living"},
    {"folder":"Decisions","role":"decision"},
    {"field":"type","value":"journal","role":"journal"}]}}"#;

#[test]
fn the_first_rule_that_fits_tells_the_role_of_a_document() {
    let written = settings(ROLES);
    let again = ProjectSettings::parse(&written.to_document(), &HotRuleRegistry::standard());
    assert_eq!(again.unwrap(), written);
    let is_journal = |field: &str, value: &str| (field, value) == ("type", "journal");
    for (path, says_journal, role) in [
        ("Decisions/a.md", false, DocumentRole::Decision),
        ("decisions/2026/a.md", true, DocumentRole::Decision),
        ("Decisions/Drafts/a.md", false, DocumentRole::Living),
        ("Old/Decisions/a.md", false, DocumentRole::Living),
        ("Decisions of others/a.md", false, DocumentRole::Living),
        ("Decisions.md", true, DocumentRole::Journal),
        ("a.md", false, DocumentRole::Living),
    ] {
        let path = DocumentPath::parse(path).unwrap();
        let says = |field: &str, value: &str| says_journal && is_journal(field, value);
        assert_eq!(written.knowledge().role_of(&path, says), role, "{path}");
    }
}

#[test]
fn a_rule_of_a_role_that_tells_no_document_is_refused_by_its_number() {
    let unclear = "knowledge role 2: a role is told by folder, or by field and value";
    let long = "a".repeat(101);
    for (rule, refusal) in [
        (r#""role":"journal""#, unclear),
        (r#""field":"type","role":"journal""#, unclear),
        (r#""value":"journal","role":"journal""#, unclear),
        (
            r#""folder":"a","field":"b","value":"c","role":"journal""#,
            unclear,
        ),
        (
            r#""folder":"../a","role":"journal""#,
            "knowledge role 2: folder: \"..\" begins with a dot",
        ),
        (
            r#""field":" ","value":"c","role":"journal""#,
            "knowledge role 2: \" \" is not 1 to 100 characters on one line",
        ),
        (
            &format!(r#""field":"a","value":"{long}","role":"journal""#),
            &format!("knowledge role 2: \"{long}\" is not 1 to 100 characters on one line"),
        ),
    ] {
        let written = format!(
            r#"{{"knowledge":{{"roles":[{{"folder":"a","role":"decision"}},{{{rule}}}]}}}}"#
        );
        let refused = ProjectSettings::parse(&document(&written), &HotRuleRegistry::standard());
        assert_eq!(refused.unwrap_err().to_string(), refusal, "{rule}");
    }
    let rules = |count| vec![r#"{"folder":"a","role":"decision"}"#; count].join(",");
    let written = |count| format!(r#"{{"knowledge":{{"roles":[{}]}}}}"#, rules(count));
    assert_eq!(settings(&written(100)).knowledge().roles.len(), 100);
    let refused = ProjectSettings::parse(&document(&written(101)), &HotRuleRegistry::standard());
    let refusal = "knowledge names more than 100 roles";
    assert_eq!(refused.unwrap_err().to_string(), refusal);
}

#[test]
fn the_project_says_by_which_words_a_document_is_superseded() {
    let sign = |written: &str| {
        let written = settings(written);
        let again = ProjectSettings::parse(&written.to_document(), &HotRuleRegistry::standard());
        assert_eq!(again.unwrap(), written);
        written.knowledge().superseded.clone()
    };
    let usual = sign("{}");
    assert_eq!(usual.field(), "status");
    for (value, is_superseded) in [
        ("superseded", true),
        ("Superseded by [[Another]]", true),
        ("supersededness", false),
        ("accepted, superseded", false),
        ("", false),
    ] {
        assert_eq!(usual.is_said_by(value), is_superseded, "{value}");
    }
    let own = sign(r#"{"knowledge":{"superseded":{"field":"state","value":"out of date"}}}"#);
    assert_eq!(own.field(), "state");
    assert!(own.is_said_by("out of date"));
    assert!(!own.is_said_by("superseded"));

    let empty = document(r#"{"knowledge":{"superseded":{"field":"state","value":" "}}}"#);
    let refused = ProjectSettings::parse(&empty, &HotRuleRegistry::standard());
    assert_eq!(
        refused.unwrap_err().to_string(),
        "knowledge superseded: \" \" is not 1 to 100 characters on one line"
    );
}

#[test]
fn without_knowledge_everything_else_stays() {
    let whole = settings(&ROLES.replacen('{', r#"{"stale_after":"2d","#, 1));
    let older = whole.without_knowledge();
    assert_eq!(*older.knowledge(), KnowledgeSettings::default());
    let mut expected = whole.to_document();
    assert!(expected.knowledge.take().is_some());
    assert_eq!(older.to_document(), expected);
}
