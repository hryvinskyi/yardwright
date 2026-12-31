//! What the reading of the tracker makes of what it reads: an issue's title and summary, a
//! comment's note, the markers yw leaves, what is done with a board row, the stage an adopted row
//! gives an item, the item field a board value names, and where a pass picks up.

use crate::ids::ItemId;
use crate::item::{Severity, Stage};
use crate::member::ExternalLogin;
use crate::settings::Columns;
use crate::tracker::{
    ColumnName, IssueNumber, RowSeen, RowVerdict, adopted_stage, comment_note, issue_summary,
    issue_title, listed_name, marked_item, resume_order, row_verdict, shown_severity,
    written_by_yw,
};

fn number(n: u64) -> IssueNumber {
    IssueNumber::new(n).unwrap()
}

#[test]
fn an_issue_title_is_kept_to_200_characters_on_one_line_and_never_empty() {
    let long = "t".repeat(201);
    let exact = "e".repeat(200);
    let rows: [(&str, &str); 4] = [
        (&long, &long[..200]),
        (&exact, &exact),
        ("Totals\tare wrong", "Totals are wrong"),
        ("   ", "Issue #7"),
    ];
    for (title, expected) in rows {
        assert_eq!(
            issue_title(title, number(7)).as_str(),
            expected,
            "{title:?}"
        );
    }
}

#[test]
fn an_issue_summary_is_the_whole_body_or_its_start_and_a_line_sending_the_reader_to_the_issue() {
    let exact = "ї".repeat(8000);
    assert_eq!(issue_summary(&exact).as_str(), exact);
    let closing = "\n\n… The full text is on the issue.";
    let start = "ї".repeat(8000 - closing.chars().count());
    assert_eq!(
        issue_summary(&"ї".repeat(8001)).as_str(),
        format!("{start}{closing}")
    );
    assert_eq!(
        issue_summary("First line\r\n\tsecond\u{7}line").as_str(),
        "First line\n\tsecondline"
    );
    assert!(issue_summary("").is_none());
}

#[test]
fn a_comment_over_2000_characters_is_cut_with_a_closing_line_sending_the_reader_to_the_issue() {
    let long = format!("{}{}", "a".repeat(1500), "b".repeat(1500));
    let note = comment_note(&long).unwrap();
    let text = note.as_str();
    assert!(text.chars().count() <= 2000, "{}", text.chars().count());
    assert!(
        text.starts_with(&"a".repeat(1500)),
        "the text is kept from its start"
    );
    assert!(
        text.ends_with("The full text is on the issue."),
        "{}",
        &text[text.len() - 80..]
    );
    let exact = "c".repeat(2000);
    assert_eq!(comment_note(&exact).unwrap().as_str(), exact);
}

#[test]
fn a_comment_keeps_its_line_breaks_and_one_with_no_text_makes_no_note() {
    assert_eq!(
        comment_note("Seen on staging\r\n\tagain\u{1b}.")
            .unwrap()
            .as_str(),
        "Seen on staging\n\tagain."
    );
    assert_eq!(comment_note(" \r\n "), None);
}

fn login(text: &str) -> ExternalLogin {
    ExternalLogin::parse(text).unwrap()
}

#[test]
fn an_issue_body_names_the_item_whose_marker_it_carries_and_a_comments_marker_names_none() {
    let filers = [login("alice-gh")];
    let rows = [
        ("What it is about.\n\n<!-- yw item 12 -->", Some(ItemId(12))),
        ("<!-- yw item 12 note 3 -->", None),
        ("<!-- yw item twelve -->", None),
        ("No marker here.", None),
    ];
    for (body, expected) in rows {
        assert_eq!(
            marked_item(body, Some(&login("alice-gh")), &filers),
            expected,
            "{body:?}"
        );
    }
}

#[test]
fn a_marked_issue_names_its_item_only_when_a_login_yw_opens_issues_under_opened_it() {
    let filers = [login("alice-gh"), login("bob-gh")];
    let body = "Opened by hand.\n\n<!-- yw item 12 -->";
    let rows = [
        (Some(login("bob-gh")), Some(ItemId(12))),
        (Some(login("Bob-GH")), Some(ItemId(12))),
        (Some(login("dave-gh")), None),
        (None, None),
    ];
    for (author, expected) in rows {
        assert_eq!(
            marked_item(body, author.as_ref(), &filers),
            expected,
            "{author:?}"
        );
    }
}

#[test]
fn a_comment_carrying_one_of_yws_markers_was_written_by_yw() {
    assert!(written_by_yw(
        "Verified.\n\n<!-- yw item 4 evidence abc -->"
    ));
    assert!(written_by_yw("Shipped.\n\n<!-- yw comment release-7 -->"));
    assert!(!written_by_yw("Verified on staging."));
}

fn columns() -> Columns {
    let name = |text: &str| Some(ColumnName::parse(text).unwrap());
    Columns {
        published: name("Todo"),
        claimed: name("In progress"),
        in_review: name("Code review"),
        ready_for_qa: name("Ready for QA"),
    }
}

fn seen<'a>(written: Option<Option<&'a str>>, shown: Option<&'a str>) -> RowSeen<'a> {
    RowSeen {
        written,
        shown,
        stage: Stage::Claimed,
        closed: false,
        fields_waiting: false,
    }
}

#[test]
fn a_row_seen_for_the_first_time_is_adopted_and_a_hand_move_to_a_mapped_column_is_written_back() {
    let closed = RowSeen {
        closed: true,
        ..seen(Some(Some("In progress")), Some("Todo"))
    };
    let waiting = RowSeen {
        fields_waiting: true,
        ..seen(Some(Some("In progress")), Some("Todo"))
    };
    let rows = [
        (
            "first sight",
            seen(None, Some("Code review")),
            RowVerdict::Adopt,
        ),
        ("closed issue", closed, RowVerdict::Leave),
        (
            "unmapped column",
            seen(Some(Some("In progress")), Some("Done")),
            RowVerdict::Leave,
        ),
        (
            "no column at all",
            seen(Some(Some("In progress")), None),
            RowVerdict::Leave,
        ),
        ("a write of yw's waits", waiting, RowVerdict::Leave),
        (
            "as yw wrote it",
            seen(Some(Some("In progress")), Some("in progress")),
            RowVerdict::Leave,
        ),
        (
            "the board's longer label of yw's column",
            seen(Some(Some("In progress")), Some("In progress (team)")),
            RowVerdict::Leave,
        ),
        (
            "moved by hand",
            seen(Some(Some("In progress")), Some("Todo")),
            RowVerdict::WriteBack,
        ),
    ];
    for (case, row, expected) in rows {
        assert_eq!(row_verdict(&row, &columns()), expected, "{case}");
    }
}

#[test]
fn an_adopted_ready_for_qa_row_moves_a_claimed_item_there_and_nothing_else_moves_a_stage() {
    let rows = [
        (
            Some("Ready for QA"),
            Stage::Claimed,
            Some(Stage::ReadyForQa),
        ),
        (
            Some("Ready for QA"),
            Stage::InReview,
            Some(Stage::ReadyForQa),
        ),
        (Some("Ready for QA"), Stage::ReadyForQa, None),
        (Some("Ready for QA"), Stage::Open, None),
        (Some("Code review"), Stage::Claimed, None),
        (None, Stage::Claimed, None),
    ];
    for (shown, stage, expected) in rows {
        assert_eq!(
            adopted_stage(shown, &columns(), stage),
            expected,
            "{shown:?} at {stage}"
        );
    }
}

#[test]
fn a_board_value_names_the_one_listed_name_it_is_or_begins_with() {
    let names = vec!["billing".to_owned(), "search".to_owned()];
    let rows = [
        ("Billing", Some("billing")),
        ("search (web)", Some("search")),
        ("payments", None),
    ];
    for (shown, expected) in rows {
        assert_eq!(listed_name(&names, shown), expected, "{shown:?}");
    }
}

#[test]
fn a_board_value_names_the_severity_it_starts_with() {
    let rows = [
        ("S2", Some(Severity::S2)),
        ("S1 - critical", Some(Severity::S1)),
        ("high", None),
    ];
    for (shown, expected) in rows {
        assert_eq!(shown_severity(shown), expected, "{shown:?}");
    }
}

#[test]
fn a_pass_starts_where_the_last_one_stopped_and_goes_once_round_every_step() {
    let steps = ["issues", "comments", "board"];
    assert_eq!(
        resume_order(&steps, Some(&"comments")),
        ["comments", "board", "issues"]
    );
    assert_eq!(resume_order(&steps, None), steps);
    assert_eq!(resume_order(&steps, Some(&"gone")), steps);
}
