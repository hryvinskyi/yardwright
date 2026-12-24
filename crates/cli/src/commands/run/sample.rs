//! Runs as a journal holds them, for the tests of what is told of them.

use serde_json::json;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_run::{Limits, Run, RunKey, Spent, Step, Workplace};

use super::journal::Record;

/// The record of a run of item 1, with item 2 beside it, after `steps`.
pub(super) fn record(steps: Vec<Step>, safe: bool) -> Record {
    let limits = Limits::new(time::Duration::HOUR, 3, None).unwrap();
    let place = Step::Prepared(Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
    });
    let new = Run::new(RunKey::parse("r-0123456789ab").unwrap(), ItemId(1), limits);
    let run = std::iter::once(place)
        .chain(steps)
        .fold(new, |run, step| run.after(step, Spent::default()).unwrap());
    let claim =
        |item: u64| json!({"item": item, "issue": null, "claimed_at": "2026-01-02T03:04:05Z"});
    serde_json::from_value(json!({
        "title": "Round the bill", "text": "", "checkout": "widgets", "areas": [],
        "told": false, "safe_diagnostics": safe,
        "progress": {"run": run, "session": null, "summary": ""},
        "primary": claim(1), "related": [claim(2)],
    }))
    .unwrap()
}
