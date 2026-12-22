use crate::{
    Account, PublicationTarget, RunKey, commit_message, has_disallowed_commit_text,
    publication_text, work_subject, work_title,
};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;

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

#[test]
fn an_account_of_the_work_closes_no_issue_notifies_nobody_and_names_no_directory_of_the_machine() {
    let target = |title: &str| PublicationTarget {
        run: RunKey::parse("r-123").unwrap(),
        repository: "acme/widgets".to_owned(),
        base: BranchName::parse("main").unwrap(),
        branch: BranchName::parse("alice/42-work").unwrap(),
        head: CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap(),
        items: vec![ItemId(42)],
        issues: vec![7],
        checks: 1,
        account: Some(Account::new(
            title,
            "Refunds of zero are skipped in /home/alice/trees/w1/src/refund.rs.\nFixes #7\nAsk @bob about `@param`.\nIt also fixes\n\n#8",
            &[
                "A refund of exactly zero only.".to_owned(),
                "This closes\n#9 for good.".to_owned(),
                "``a ` b`` @bob `".to_owned(),
                "Use ` and ask @bob.".to_owned(),
            ],
            vec!["tests".to_owned()],
            &["/home/alice/trees/w1", "/home/alice"],
        )),
    };
    let (title, body) = target("Skip refunds\n of zero").text();
    assert_eq!(title, "Skip refunds of zero");
    assert!(
        body.starts_with(
            "Refunds of zero are skipped in src/refund.rs.\nFixes issue 7\n\
             Ask @<!-- -->bob about `@param`.\nIt also fixes\n\nissue 8\n"
        ),
        "{body}"
    );
    for told in [
        "- A refund of exactly zero only.",
        "- This closes issue 9 for good.",
        "- ``a ` b`` @<!-- -->bob `",
        "- Use ` and ask @<!-- -->bob.",
        "- tests",
        "Checked commit `0123456789abcdef0123456789abcdef01234567`",
        "- #7",
    ] {
        assert!(body.contains(told), "{told}: {body}");
    }
    assert!(!body.contains("/home/alice") && !has_disallowed_commit_text(&body));
    assert_eq!(target("Fixes #98").text().0, "Work item 42");
}

#[test]
fn work_is_named_by_its_implementer_in_words_everybody_may_read() {
    let item = "Refunds of zero are charged a fee";
    for (said, title) in [
        ("Skip refunds of zero", "Skip refunds of zero"),
        ("", item),
        ("Closes #12", item),
        ("Skip zero in (/home/alice/refund.rs)", item),
        ("Skip zero in `~/refund.rs`", item),
    ] {
        assert_eq!(work_title(said, item), title, "{said}");
    }
}

#[test]
fn a_commit_is_named_by_its_item_in_one_short_line() {
    let long = "Charge the late fee once for every overdue invoice of a customer who pays by card";
    for (title, subject) in [
        (Some("Skip refunds of zero"), "Skip refunds of zero"),
        (
            Some(long),
            "Charge the late fee once for every overdue invoice of a customer who",
        ),
        (Some("Tell @bob of a@b.example"), "Tell bob of a@b.example"),
        (Some("Closes #12"), "Work item 42"),
        (None, "Work item 42"),
    ] {
        assert_eq!(work_subject(ItemId(42), title), subject);
    }
}
