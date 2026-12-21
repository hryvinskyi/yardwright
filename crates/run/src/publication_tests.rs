use crate::{RunKey, commit_message, has_disallowed_commit_text, publication_text};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;

#[test]
fn evidence_renders_the_full_commit_review_checks_and_item_references() {
    let head = CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap();
    let (title, body) = publication_text(
        &RunKey::parse("r-123").unwrap(),
        &head,
        &[ItemId(42), ItemId(43)],
        &[214, 215],
        3,
    );
    assert_eq!(title, "Work item 42");
    for evidence in [
        "Run `r-123`",
        "Checked commit `0123456789abcdef0123456789abcdef01234567`",
        "3 required checks passed. Independent review approved the change.",
        "- 42\n- 43",
        "- #214\n- #215",
    ] {
        assert!(body.contains(evidence), "{body}");
    }
}

#[test]
fn only_non_closing_issue_references_and_human_commit_text_are_allowed() {
    let message = commit_message("Adjust refund checks", &[7, 42]);
    assert_eq!(message, "Adjust refund checks\n\nRefs #7\nRefs #42");
    assert!(!has_disallowed_commit_text(&message));
    for forbidden in [
        "Fixes #98",
        "resolves octo/example#7",
        "close: https://github.com/acme/widgets/issues/12",
        "Refunds\n\nCo-authored-by: Agent <agent@example.com>",
    ] {
        assert!(has_disallowed_commit_text(forbidden), "{forbidden}");
    }
    assert!(!has_disallowed_commit_text("Fix the returned value"));
}
