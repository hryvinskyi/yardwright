//! The value types of an item's fields, reasons and evidence.

use crate::item::{
    ChangeReason, DropReason, Environment, EnvironmentName, Evidence, EvidenceDigest, ItemError,
    ModuleName, QaSummary, Severity, Summary, WorkType,
};
use crate::settings::{ItemLists, ListKind};
use crate::testing::settings;

#[test]
fn a_severity_is_s1_to_s4_in_either_case_printed_upper_case_with_s1_the_most_severe() {
    let cases: &[(&str, Option<Severity>)] = &[
        ("S1", Some(Severity::S1)),
        ("s2", Some(Severity::S2)),
        ("S3", Some(Severity::S3)),
        ("S4", Some(Severity::S4)),
        ("S0", None),
        ("S5", None),
        ("high", None),
    ];
    for (text, expected) in cases {
        assert_eq!(Severity::parse(text).ok(), *expected, "{text:?}");
    }
    assert_eq!(Severity::parse("s2").unwrap().to_string(), "S2");
    assert_eq!(
        Severity::parse("S5").unwrap_err().code(),
        "invalid_severity"
    );
    let mut sorted = vec![Severity::S3, Severity::S1, Severity::S4, Severity::S2];
    sorted.sort();
    assert_eq!(
        sorted,
        [Severity::S1, Severity::S2, Severity::S3, Severity::S4]
    );
}

fn lists() -> ItemLists {
    settings(
        r#"{"lists":{"modules":["billing","search"],
                     "environments":["production","staging"],
                     "work_types":["code","infra"]}}"#,
    )
    .lists()
    .clone()
}

fn refusal(error: &ItemError) -> (&'static str, ListKind, &str, Vec<&str>) {
    match error {
        ItemError::NotInList {
            list,
            name,
            allowed,
        } => (
            error.code(),
            *list,
            name.as_str(),
            allowed.iter().map(String::as_str).collect(),
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_module_environment_or_work_type_is_one_its_projects_list_declares() {
    let lists = lists();
    assert_eq!(
        ModuleName::parse("billing", &lists).unwrap().as_str(),
        "billing"
    );
    assert_eq!(
        EnvironmentName::parse("staging", &lists).unwrap().as_str(),
        "staging"
    );
    assert_eq!(WorkType::parse("infra", &lists).unwrap().as_str(), "infra");
    assert_eq!(
        refusal(&ModuleName::parse("payments", &lists).unwrap_err()),
        (
            "unknown_module",
            ListKind::Modules,
            "payments",
            vec!["billing", "search"]
        )
    );
    assert_eq!(
        refusal(&EnvironmentName::parse("qa", &lists).unwrap_err()),
        (
            "unknown_environment",
            ListKind::Environments,
            "qa",
            vec!["production", "staging"]
        )
    );
    assert_eq!(
        refusal(&WorkType::parse("docs", &lists).unwrap_err()),
        (
            "unknown_work_type",
            ListKind::WorkTypes,
            "docs",
            vec!["code", "infra"]
        )
    );
    assert_eq!(
        refusal(&ModuleName::parse("production", &lists).unwrap_err()).0,
        "unknown_module",
        "a name another list declares is not a module"
    );
}

#[test]
fn a_field_whose_list_the_settings_do_not_declare_is_refused_with_nothing_allowed() {
    let none = settings("{}").lists().clone();
    let error = ModuleName::parse("billing", &none).unwrap_err();
    assert_eq!(
        refusal(&error),
        ("unknown_module", ListKind::Modules, "billing", vec![])
    );
    assert_eq!(
        error.to_string(),
        "the project's settings declare no modules, so an item's module cannot be set"
    );
    let named = ModuleName::parse("payments", &lists()).unwrap_err();
    assert_eq!(
        named.to_string(),
        "'payments' is not one of the project's modules: billing, search"
    );
}

#[test]
fn a_summary_is_up_to_8000_characters_with_line_breaks_and_tabs_and_empty_means_none() {
    let cases: &[(String, bool)] = &[
        ("ї".repeat(8000), true),
        ("s".repeat(8001), false),
        ("first line\n\tsecond line".to_owned(), true),
        ("a\rreturn".to_owned(), false),
    ];
    for (text, ok) in cases {
        assert_eq!(
            Summary::parse(text).is_ok(),
            *ok,
            "{} characters",
            text.chars().count()
        );
    }
    assert!(Summary::parse("").unwrap().is_none());
    assert!(Summary::parse("   ").unwrap().is_none());
    assert!(!Summary::parse("x").unwrap().is_none());
    assert_eq!(
        Summary::parse("a\rreturn").unwrap_err().code(),
        "invalid_summary"
    );
}

#[test]
fn the_start_of_a_summary_is_its_first_600_characters_and_a_mark_of_what_is_left_out() {
    let whole = "ї".repeat(600);
    assert_eq!(Summary::start_of(&whole), whole);
    assert_eq!(Summary::start_of(&format!("{whole}x")), format!("{whole}…"));
}

#[test]
fn a_reason_for_a_change_or_a_drop_is_one_line_of_1_to_300_characters() {
    let cases: &[(String, bool)] = &[
        ("r".repeat(300), true),
        ("r".repeat(301), false),
        (String::new(), false),
        ("two\nlines".to_owned(), false),
    ];
    for (text, ok) in cases {
        assert_eq!(ChangeReason::parse(text).is_ok(), *ok, "change {text:?}");
        assert_eq!(DropReason::parse(text).is_ok(), *ok, "drop {text:?}");
    }
    assert_eq!(
        ChangeReason::parse("").unwrap_err().code(),
        "invalid_reason"
    );
}

#[test]
fn the_summary_of_a_check_is_one_line_of_1_to_280_characters() {
    for (text, ok) in [
        ("ї".repeat(280), true),
        ("s".repeat(281), false),
        (" ".to_owned(), false),
        ("two\nlines".to_owned(), false),
    ] {
        assert_eq!(QaSummary::parse(&text).is_ok(), ok, "{text:?}");
    }
}

#[test]
fn evidence_is_1_to_60000_bytes() {
    let cases: &[(String, bool)] = &[
        ("e".repeat(60_000), true),
        ("e".repeat(60_001), false),
        ("é".repeat(30_000), true),
        ("é".repeat(30_001), false),
        (String::new(), false),
    ];
    for (text, ok) in cases {
        assert_eq!(Evidence::parse(text).is_ok(), *ok, "{} bytes", text.len());
    }
    assert_eq!(Evidence::parse("").unwrap_err().code(), "invalid_evidence");
}

#[test]
fn an_evidence_digest_is_64_lowercase_hexadecimal_digits() {
    let full = "0123456789abcdef".repeat(4);
    let upper = format!("{}A", &full[..63]);
    let cases = [
        (full.clone(), true),
        (full[..63].to_owned(), false),
        (format!("{full}0"), false),
        (upper, false),
    ];
    for (text, ok) in cases {
        assert_eq!(EvidenceDigest::parse(&text).is_ok(), ok, "{text}");
    }
    assert_eq!(
        EvidenceDigest::parse("").unwrap_err().code(),
        "invalid_evidence"
    );
}

#[test]
fn an_environment_a_deployment_names_is_1_to_32_lowercase_letters_digits_or_dashes() {
    let cases: &[(String, bool)] = &[
        ("production".to_owned(), true),
        ("eu-west-2".to_owned(), true),
        ("e".repeat(32), true),
        ("e".repeat(33), false),
        ("Production".to_owned(), false),
        (String::new(), false),
    ];
    for (text, ok) in cases {
        assert_eq!(Environment::parse(text).is_ok(), *ok, "{text:?}");
    }
}
