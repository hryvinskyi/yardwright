//! What a merge says of the work that a run did.

use serde_json::json;
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::PublicationTarget;

use super::merge_evidence;

#[test]
fn a_merge_tells_whether_the_work_was_reviewed_and_names_what_came_after_it_was_checked() {
    let checked = "1".repeat(40);
    let later = "2".repeat(40);
    let target = |unreviewed: bool| -> PublicationTarget {
        serde_json::from_value(json!({
            "run": "r-1",
            "repository": "acme/widgets",
            "base": "main",
            "branch": "alice/42-work",
            "head": checked,
            "items": [42],
            "issues": [],
            "checks": 2,
            "unreviewed": unreviewed,
        }))
        .unwrap()
    };
    let pull = PrRef::parse("acme/widgets#7").unwrap();
    let run = format!("Pull request {pull} merged. Run r-1 checked commit {checked}.");
    let reviewed = "2 required checks passed and independent review approved it.";
    let not_reviewed = "2 required checks passed. No independent review was made.";
    let added = format!("Commits added after it, up to {later}, were not checked by the run.");
    for (unreviewed, merged, says) in [
        (false, &checked, format!("{run} {reviewed}")),
        (true, &checked, format!("{run} {not_reviewed}")),
        (true, &later, format!("{run} {not_reviewed} {added}")),
    ] {
        let merged = CommitSha::parse(merged).unwrap();
        assert_eq!(merge_evidence(&target(unreviewed), &pull, &merged), says);
    }
}
