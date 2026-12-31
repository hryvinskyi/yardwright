use super::*;

/// A file of one case with these lines beside its name and its outcome.
fn with(outcome: &str, lines: &str) -> String {
    format!("contract = 1\n\n[[cases]]\nname = \"One\"\noutcome = \"{outcome}\"\n{lines}\n")
}

#[test]
fn a_case_stands_still_at_the_moment_that_its_date_names() {
    let text = with("passed", "now = 1970-01-02T02:00:00+02:00");
    let cases = cases_in(&text).unwrap();
    assert_eq!(cases[0].now, Some(24 * 60 * 60));
}

#[test]
fn a_file_that_cannot_be_tried_is_refused_with_the_reason() {
    let service = |lines: &str| {
        let lines = format!("[[cases.services]]\nvariable = \"REGISTRY\"\n{lines}");
        with("passed", &lines)
    };
    let twice = with("passed", "") + "[[cases]]\nname = \"One\"\noutcome = \"passed\"\n";
    let rows = [
        ("contract = 2\nother = 1\n".to_owned(), "contract 2"),
        ("contract = 1\n".to_owned(), "it has no case"),
        (with("passed", "file = {}"), "line 6: "),
        (with("fine", ""), "line 5: "),
        (twice, "two cases are called 'One'"),
        (
            "contract = 1\n[[cases]]\nname = \" \"\noutcome = \"passed\"\n".to_owned(),
            "number 1 has an empty name",
        ),
        (with("passed", "files = { \"../a\" = \"\" }"), "'../a'"),
        (
            with("passed", "files = { \"a/.GIT/config\" = \"\" }"),
            "'a/.GIT/config'",
        ),
        (with("passed", "seconds_left = 0"), "from 1 to 3600"),
        (with("passed", "seconds_left = 3601"), "from 1 to 3600"),
        (with("passed", "now = 2026-01-31"), "with its offset"),
        (
            with("passed", "now = 1969-12-31T23:59:59Z"),
            "not before 1970",
        ),
        (with("violated", "findings = []"), "findings is empty"),
        (
            with(
                "passed",
                "findings = [{ file = \"a\", rule = \"licence\" }]",
            ),
            "'violated' only",
        ),
        (
            service("[cases.variables]\nREGISTRY = \"here\""),
            "REGISTRY is given twice",
        ),
        (
            with(
                "violated",
                "findings = [{ file = \"a\", line = 0, rule = \"licence\" }]",
            ),
            "the line 0 of 'a'",
        ),
        (
            service("answers = [{ path = \"/\", method = \"get\" }]"),
            "'get' is no method",
        ),
        (
            service("answers = [{ path = \"/\", status = 204, body = \"MIT\" }]"),
            "status 204 has no body",
        ),
        (service("answers = [{ path = \"a\" }]"), "'a' is no path"),
        (service("answers = [{ path = \"/a b\" }]"), "is no path"),
        (
            service("answers = [{ path = \"/a\" }, { path = \"/a\" }]"),
            "two answers for 'GET /a'",
        ),
        (
            service("answers = [{ path = \"/\", status = 199 }]"),
            "from 200 to 599",
        ),
        (
            service("answers = [{ path = \"/\", headers = { \"a b\" = \"\" } }]"),
            "'a b' is no header",
        ),
        (
            service("answers = [{ path = \"/\", headers = { Connection = \"close\" } }]"),
            "set by the service itself",
        ),
    ];
    for (text, why) in rows {
        let refused = cases_in(&text).expect_err(&text).to_string();
        assert!(refused.contains(why), "{text}\n{refused}");
    }
}
