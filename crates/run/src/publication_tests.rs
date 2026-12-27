//! What a publication says by itself: its evidence, its commit messages, and the text of a record.

use crate::{
    PublicationTarget, RunKey, commit_message, has_disallowed_commit_text, publication_text,
};
use serde_json::{Value, json};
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
        false,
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
        "Closes gh-12.",
        "Fixes acme/widgets#7!",
        "Refunds\n\nCo-authored-by: Agent <agent@example.com>",
    ] {
        assert!(has_disallowed_commit_text(forbidden), "{forbidden}");
    }
    for allowed in ["Fix the returned value", "Fix GH-2fa sign-in"] {
        assert!(!has_disallowed_commit_text(allowed), "{allowed}");
    }
}

#[test]
fn a_publication_an_earlier_version_recorded_keeps_the_text_it_was_opened_with() {
    let evidence = "Run `r-123`\n\nChecked commit `0123456789abcdef0123456789abcdef01234567`\n\n\
                    2 required checks passed. Independent review approved the change.\n\n\
                    Work items\n- 42\n- 43\n\nRelated issues\n- #7\n";
    let mut record = json!({
        "run": "r-123",
        "repository": "acme/widgets",
        "base": "main",
        "branch": "alice/42-work",
        "head": "0123456789abcdef0123456789abcdef01234567",
        "items": [42, 43],
        "issues": [7],
        "checks": 2,
        "account": {
            "title": "Skip refunds of zero",
            "summary": "Refunds of zero are skipped.\n\nAsk @<!-- -->bob about <b>`@param`</b>.",
            "assumptions": ["A refund of exactly zero only.", "Use ` and ask @<!-- -->bob."],
            "checks": ["tests", "lint <all>"]
        }
    });
    let told = format!(
        "Refunds of zero are skipped.\n\nAsk @<!-- -->bob about <b>`@param`</b>.\n\n\
         ## Choices the item left open\n\n- A refund of exactly zero only.\n\
         - Use ` and ask @<!-- -->bob.\n\n\
         ## Checked\n\n- tests\n- lint <all>\n\n---\n{evidence}"
    );
    let text_of = |record: &Value| {
        let target: PublicationTarget = serde_json::from_value(record.clone()).unwrap();
        assert_eq!(serde_json::to_value(&target).unwrap(), *record);
        target.text()
    };
    assert_eq!(text_of(&record), ("Skip refunds of zero".to_owned(), told));

    record.as_object_mut().unwrap().remove("account");
    let untold = ("Work item 42".to_owned(), evidence.to_owned());
    assert_eq!(text_of(&record), untold);
}

#[test]
fn a_publication_nobody_reviewed_says_so_and_still_does_when_it_is_read_again() {
    let record = json!({
        "run": "r-123",
        "repository": "acme/widgets",
        "base": "main",
        "branch": "alice/42-work",
        "head": "0123456789abcdef0123456789abcdef01234567",
        "items": [42],
        "issues": [],
        "checks": 2,
        "unreviewed": true
    });
    let target: PublicationTarget = serde_json::from_value(record.clone()).unwrap();
    assert_eq!(
        target.text().1,
        "Run `r-123`\n\nChecked commit `0123456789abcdef0123456789abcdef01234567`\n\n\
         2 required checks passed. No independent review was made.\n\nWork items\n- 42\n"
    );
    assert_eq!(serde_json::to_value(&target).unwrap(), record);
}
