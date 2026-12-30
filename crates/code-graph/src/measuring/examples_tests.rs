use yw_code_model::digest::Digest;

use super::*;

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

/// The refusal of a file with these questions.
fn refused(questions: &str) -> String {
    let text = format!(r#"{{"revision": "{REVISION}", "questions": [{questions}]}}"#);
    Examples::parse(&text).unwrap_err().to_string()
}

fn question(id: &str, fields: &str) -> String {
    format!(r#"{{"id": "{id}", {fields}}}"#)
}

#[test]
fn a_question_that_would_not_be_measured_as_written_is_refused_by_its_id() {
    let send = r#""query": "src/a.rs#send", "expected": []"#;
    for (fields, reason) in [
        (r#""asks": "used_by""#, "needs a relation"),
        (r#""asks": "uses""#, "needs a relation"),
        (
            r#""asks": "implementations", "relation": "calls""#,
            "has a relation",
        ),
        (r#""asks": "search", "relation": "calls""#, "has a relation"),
        (r#""asks": "type", "relation": "calls""#, "has a relation"),
        (r#""asks": "type""#, "name a place"),
        (r#""asks": "callers""#, "unknown variant"),
        (r#""asks": "search", "wy": "a slip""#, "unknown field"),
        (
            r#""asks": "search", "tolerated": ["send"]"#,
            "send, which is no path#name",
        ),
        (
            r#""asks": "search", "tolerated": ["sha256:12"]"#,
            "sha256:12, which is no path#name",
        ),
        (
            r#""asks": "search", "tolerated": ["src/a.rs#send", "src/a.rs#send"]"#,
            "src/a.rs#send twice",
        ),
    ] {
        let told = refused(&question("odd-one", &format!("{send}, {fields}")));
        assert!(
            told.contains("odd-one") && told.contains(reason),
            "{fields}: {told}"
        );
    }
}

#[test]
fn questions_that_a_report_could_not_tell_apart_are_refused() {
    let one = question(
        "same",
        r#""query": "send", "asks": "search", "expected": []"#,
    );
    assert!(refused(&format!("{one}, {one}")).contains("the id same"));
    assert!(refused(&format!("{one}, {{}}")).contains("Question 2"));
}

#[test]
fn a_definition_whose_address_is_not_written_out_is_known_by_the_digest_of_it() {
    let address = "src/a.rs#send";
    let digest = Digest::of(address.as_bytes());
    let named = Named::parse(&format!("sha256:{digest}")).unwrap();
    assert!(named.is(address));
    assert!(!named.is("src/a.rs#sent"));
}
