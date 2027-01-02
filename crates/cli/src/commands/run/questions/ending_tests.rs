//! Which answers leave a run with nothing to do, so that nothing its work needs is asked for.

use serde_json::json;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_run::{Limits, Pipeline, RunKey, Workplace};

use super::*;

#[test]
fn a_decision_against_work_is_the_end_also_of_a_run_whose_pull_request_is_open() {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "decided", "title": "You decide", "steps": [
            {"name": "look", "does": "answer", "instructions": "Say what is wrong."},
            {"name": "way", "does": "decision", "question": "Mend it?", "outcomes": ["mend", "tell"]},
            {"name": "fix", "does": "work", "when": {"way": ["mend"]}},
            {"name": "checks", "does": "checks", "when": {"way": ["mend"]}},
        ],
    }))
    .unwrap();
    let place = Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
        from: None,
    };
    let assigned = Step::AssignedIn {
        place: Box::new(place.clone()),
        pull: "acme/api#12".parse().unwrap(),
    };
    for begun in [Vec::new(), vec![assigned]] {
        let limits = Limits::new(time::Duration::HOUR, 0, None).unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let run = Run::new(key, ItemId(1), limits).following(pipeline.clone());
        let looked = Step::Explained {
            text: "It rounds twice.".to_owned(),
            outcome: None,
            said: None,
        };
        let steps = begun
            .into_iter()
            .chain([Step::Prepared(place.clone()), looked]);
        let waiting = steps.fold(run, |run, step| run.after(step, Spent::default()).unwrap());
        assert!(is_the_end(&waiting, "tell"));
        assert!(!is_the_end(&waiting, "mend"));
    }
}
