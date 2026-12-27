//! Runs as a journal holds them, for the tests of what is told of them.

use serde_json::json;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_run::{Check, Checks, Expect, Limits, Pipeline, Run, RunKey, Spent, Step, Workplace};

use super::journal::record::Record;

/// The record of a run of item 1, with item 2 beside it, after `steps`.
pub(super) fn record(steps: Vec<Step>, safe: bool) -> Record {
    record_at(place(), "widgets", steps, safe)
}

/// The same of a run that works at `place`, in the repository of `checkout`.
pub(super) fn record_at(place: Workplace, checkout: &str, steps: Vec<Step>, safe: bool) -> Record {
    record_of(new_run(), place, checkout, steps, safe)
}

/// The record of a run that follows a pipeline of its own. After its last work come the required
/// checks and two steps with commands of their own.
pub(super) fn followed(steps: Vec<Step>) -> Record {
    let own = |name: &str, expect: &str| {
        json!({
            "name": name, "does": "checks", "expect": expect,
            "run": [{"name": name, "command": format!("make {name}")}],
        })
    };
    let work = |name: &str| json!({"name": name, "does": "work", "instructions": "Do this part."});
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "bug", "title": "A failing test first",
        "steps": [
            work("reproduce"), own("red", "fail"), work("fix"),
            {"name": "checks", "does": "checks"}, own("style", "pass"), own("links", "pass"),
            {"name": "review", "does": "review"},
        ],
    }))
    .unwrap();
    record_of(
        new_run().following(pipeline),
        place(),
        "widgets",
        steps,
        true,
    )
}

/// The record of a run that answered, as its pipeline asks, and changed nothing. It is `told` once
/// its item has the answer and a hold, and its claim was given back.
pub(super) fn answered(told: bool) -> Record {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "research", "title": "An answer, no change",
        "steps": [{"name": "research", "does": "answer", "instructions": "Answer the question."}],
    }))
    .unwrap();
    let said = Step::Explained {
        text: "Each line is rounded by itself.".to_owned(),
        said: None,
    };
    let new = new_run().following(pipeline);
    let mut record = record_of(new, place(), "widgets", vec![said], true);
    record.told = told;
    record
}

fn place() -> Workplace {
    Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
    }
}

fn new_run() -> Run {
    let limits = Limits::new(time::Duration::HOUR, 3, None).unwrap();
    Run::new(RunKey::parse("r-0123456789ab").unwrap(), ItemId(1), limits)
}

fn record_of(new: Run, place: Workplace, checkout: &str, steps: Vec<Step>, safe: bool) -> Record {
    let run = std::iter::once(Step::Prepared(place))
        .chain(steps)
        .fold(new, |run, step| run.after(step, Spent::default()).unwrap());
    let claim =
        |item: u64| json!({"item": item, "issue": null, "claimed_at": "2026-01-02T03:04:05Z"});
    serde_json::from_value(json!({
        "title": "Round the bill", "text": "", "checkout": checkout, "areas": [],
        "told": false, "safe_diagnostics": safe,
        "progress": {"run": run, "session": null, "summary": ""},
        "primary": claim(1), "related": [claim(2)],
    }))
    .unwrap()
}

/// The end of the checks, each with one of `results`.
pub(super) fn checked(results: &[bool]) -> Step {
    let check = |passed: &bool| Check {
        name: "tests".to_owned(),
        expect: Expect::Pass,
        passed: *passed,
        output: String::new(),
        whole: None,
    };
    Step::Checked(Checks::new(results.iter().map(check).collect()).unwrap())
}
