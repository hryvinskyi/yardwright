//! Whether an answer is the one that a case wants.

use std::sync::atomic::AtomicBool;

use yw_extension_stand::Stopped;

use crate::desk::{Desk, LICENCES, names};

/// Two files, one of them without a licence.
const ONE_WITHOUT: &str =
    "files = { \"src/a.rs\" = \"// SPDX: MIT\\n\", \"src/b b.rs\" = \"fn b() {}\\n\" }\n";

#[test]
fn an_extension_that_answers_as_its_cases_want_has_nothing_amiss() {
    let desk = Desk::new(LICENCES, "");
    let ignored = "files = { \".gitignore\" = \"SPDX\\nbuild\\n\", \"build/c.rs\" = \"c\" }\n";
    let rows = [
        "outcome = \"passed\"\n".to_owned(),
        "outcome = \"passed\"\nfiles = { \"a.rs\" = \"// SPDX: MIT\" }\n".to_owned(),
        format!("outcome = \"violated\"\n{ONE_WITHOUT}"),
        format!(
            "outcome = \"violated\"\n{ONE_WITHOUT}findings = [{{ file = \"src/b b.rs\", rule = \"licence\" }}]"
        ),
        format!(
            "outcome = \"violated\"\n{ignored}findings = [{{ file = \"build/c.rs\", line = 1, rule = \"licence\" }}]"
        ),
    ];
    for lines in rows {
        assert_eq!(desk.tried(&lines), [], "{lines}");
    }
}

#[test]
fn another_answer_is_told_with_how_it_differs() {
    let desk = Desk::new(LICENCES, "");
    let other = desk.tried(&format!("outcome = \"passed\"\n{ONE_WITHOUT}"));
    assert_eq!(names(&other), ["other_outcome"]);
    let text = other[0].to_string();
    assert!(
        text.contains("'violated' for src/b b.rs:1 (licence)") && text.contains("wants 'passed'"),
        "{text}"
    );

    let elsewhere = "findings = [{ file = \"src/b b.rs\", line = 2, rule = \"licence\" }]";
    let elsewhere = desk.tried(&format!("outcome = \"violated\"\n{ONE_WITHOUT}{elsewhere}"));
    let elsewhere: Vec<String> = elsewhere.iter().map(ToString::to_string).collect();
    assert_eq!(
        elsewhere,
        [
            "it did not find src/b b.rs:2 (licence)",
            "it found src/b b.rs:1 (licence), which the case does not name",
        ]
    );
}

/// Two places in one file: the one that names no line is content with whichever the other leaves.
#[test]
fn a_place_without_a_line_takes_none_that_another_one_names() {
    let finding = |line| {
        format!("{{\"file\":\"a\",\"line\":{line},\"rule\":\"licence\",\"text\":\"No licence\"}}")
    };
    let answer = format!(
        "says '{{\"outcome\":\"violated\",\"covered\":\"all\",\"findings\":[{},{}]}}'",
        finding(1),
        finding(2)
    );
    let desk = Desk::new(&answer, "");
    let lines = "outcome = \"violated\"\nfindings = [{ file = \"a\", rule = \"licence\" }, \
                 { file = \"a\", line = 1, rule = \"licence\" }]";
    assert_eq!(desk.tried(lines), []);
}

#[test]
fn an_extension_that_does_not_answer_is_told_with_what_it_printed_beside() {
    let desk = Desk::new("echo 'no such tool' >&2\nexit 3", "");
    let amiss = desk.tried("outcome = \"passed\"\n");
    assert_eq!(names(&amiss), ["no_answer"]);
    let told = format!("{:?}", amiss[0]);
    assert!(
        told.contains("no such tool") && told.contains("exit status: 3"),
        "{told}"
    );
}

#[test]
fn a_case_that_does_not_fit_the_extension_is_not_tried() {
    let asks =
        "variables = [\"TOKEN\"]\nsettings = { allow = { type = \"text\", required = true } }\n";
    let fits = "outcome = \"passed\"\nsettings = { allow = \"MIT\" }\n";
    let program = Desk::new("passes", asks);
    let module = Desk::of_module("variables = [\"TOKEN\"]\n");
    let service = "[[cases.services]]\nvariable = \"TOKEN\"\n";
    let rows = [
        (&program, "outcome = \"passed\"\n".to_owned(), "'allow'"),
        (&program, fits.to_owned(), "asks for the variable TOKEN"),
        (
            &program,
            format!("{fits}variables = {{ TOKEN = \"\" }}"),
            "TOKEN is empty",
        ),
        (
            &program,
            format!("{fits}variables = {{ TOKEN = \"t-1\", REGION = \"eu\" }}"),
            "gives the variable REGION",
        ),
        (
            &program,
            format!("{fits}variables = {{ TOKEN = \"t-1\" }}\nnow = 2026-01-31T12:00:00Z"),
            "only a module has a calendar",
        ),
        (
            &module,
            format!("outcome = \"passed\"\n{service}"),
            "a module reaches no service",
        ),
    ];
    for (desk, lines, why) in rows {
        let amiss = desk.tried(&lines);
        assert_eq!(names(&amiss), ["not_tried"], "{lines}");
        assert!(amiss[0].to_string().contains(why), "{}", amiss[0]);
    }
}

#[test]
fn a_person_who_stops_it_is_told_no_result() {
    let desk = Desk::new("passes", "");
    let stopped = desk.tried_until("outcome = \"passed\"\n", &AtomicBool::new(true));
    assert_eq!(stopped, Err(Stopped));
}
