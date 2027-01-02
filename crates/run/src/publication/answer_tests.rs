//! What a step that only answers says to the person who reads it.

use crate::{NamedView, Report, answer_of};

#[test]
fn an_answer_is_its_summary_with_the_choices_below_and_nothing_without_a_summary() {
    let report = |summary: &str, assumptions: &[&str]| Report {
        title: "A title".to_owned(),
        why: "A reason.".to_owned(),
        changes: vec!["A change.".to_owned()],
        summary: summary.to_owned(),
        assumptions: assumptions.iter().map(|&one| one.to_owned()).collect(),
        reply: "A reply.".to_owned(),
        views: vec![NamedView {
            name: "cart".to_owned(),
            caption: "A caption.".to_owned(),
        }],
        no_views: "No page.".to_owned(),
        outcome: "bug".to_owned(),
    };
    let choices = [
        "Only refunds of\nexactly zero.",
        "\u{7}",
        "/home/alice/a.rs stays.",
    ];
    for (summary, assumptions, told) in [
        ("The fee.\n\nIn b.rs.", &[][..], "The fee.\n\nIn b.rs."),
        (
            "The fee.",
            &choices[..],
            "The fee.\n\n## Choices the item left open\n\n- Only refunds of exactly zero.\n- a.rs stays.",
        ),
        ("\u{7} \n", &choices[..], ""),
    ] {
        let answer = answer_of(&report(summary, assumptions), &["/home/alice"]);
        assert_eq!(answer, told);
    }
}
