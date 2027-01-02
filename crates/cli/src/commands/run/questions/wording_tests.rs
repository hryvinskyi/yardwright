//! What the command line says to a person whose run waits for them.

use serde_json::json;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_run::{Limits, Pipeline, Questions, RunKey, Spent, Step, Workplace};

use super::*;
use crate::commands::run::journal::record::RemoteAnswer;
use crate::commands::run::sample::record;

/// A run of a plan that its person approves, after its plan or the question it asks `instead`.
fn waiting(instead: Option<&str>) -> Run {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "planned", "title": "A plan first", "steps": [
            {"name": "plan", "does": "answer", "instructions": "Say how."},
            {"name": "agreed", "does": "approval"},
        ],
    }))
    .unwrap();
    waiting_in(pipeline, instead)
}

/// The same of a run that follows `pipeline`.
fn waiting_in(pipeline: Pipeline, instead: Option<&str>) -> Run {
    let said = match instead {
        Some(question) => Step::Asked(Questions::new(vec![question.to_owned()]).unwrap()),
        None => Step::Explained {
            text: "Round each line.".to_owned(),
            outcome: None,
            said: None,
        },
    };
    after(pipeline, said)
}

/// A run that follows `pipeline` and whose agent came to this step in the first of its steps.
fn after(pipeline: Pipeline, said: Step) -> Run {
    let limits = Limits::new(time::Duration::HOUR, 0, None).unwrap();
    let prepared = Step::Prepared(Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
        from: None,
    });
    let run = Run::new(RunKey::parse("r-0123456789ab").unwrap(), ItemId(1), limits);
    [prepared, said]
        .into_iter()
        .fold(run.following(pipeline), |run, step| {
            run.after(step, Spent::default()).unwrap()
        })
}

#[test]
fn a_person_is_told_how_to_approve_an_answer_and_how_to_answer_a_question() {
    for (instead, says) in [
        (
            None,
            "Approve it with yw run answer r-0123456789ab Approve, or say what to change with \
             yw run answer r-0123456789ab \"<your changes>\", or stop the run with \
             yw run stop r-0123456789ab.",
        ),
        (
            Some("Which rate?"),
            "Answer with yw run answer r-0123456789ab \"<your answer>\", or stop the run with \
             yw run stop r-0123456789ab.",
        ),
    ] {
        assert_eq!(how_to_answer(&waiting(instead)), says);
    }
}

#[test]
fn a_person_is_told_what_they_can_decide_and_how_to_say_so() {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "decided", "title": "You decide", "steps": [
            {"name": "look", "does": "answer", "instructions": "Say what is wrong."},
            {"name": "way", "does": "decision", "question": "Mend it?", "outcomes": ["mend", "tell"]},
        ],
    }))
    .unwrap();
    assert_eq!(
        how_to_answer(&waiting_in(pipeline, None)),
        "Decide with yw run answer r-0123456789ab <word>, with one of these words: mend, tell; or say what \
         to change in the answer with yw run answer r-0123456789ab \"<your changes>\", or stop the run with \
         yw run stop r-0123456789ab."
    );
}

#[test]
fn a_person_reads_what_an_answer_comes_to_before_they_approve_it() {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "sorted", "title": "Sorted first", "steps": [
            {"name": "sort", "does": "answer", "instructions": "Say what it is.", "outcomes": ["bug", "wish"]},
            {"name": "agreed", "does": "approval"},
        ],
    }))
    .unwrap();
    let said = Step::Explained {
        text: "It rounds twice.".to_owned(),
        outcome: StepOutcome::parse("bug").ok(),
        said: None,
    };
    let mut record = record(vec![], true);
    record.progress.run = after(pipeline, said);
    record.told = true;
    let asked = what_is_asked(&record).unwrap();
    assert!(
        asked.starts_with("The answer of step `sort` comes to `bug`.\n"),
        "{asked}"
    );
}

#[test]
fn a_person_reads_what_the_answer_comes_to_that_a_run_ends_with() {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "sorted", "title": "Sorted first", "steps": [
            {"name": "sort", "does": "answer", "instructions": "Say what it is.", "outcomes": ["bug", "wish"]},
            {"name": "fix", "does": "work", "when": {"sort": ["bug"]}},
            {"name": "checks", "does": "checks", "when": {"sort": ["bug"]}},
        ],
    }))
    .unwrap();
    for (outcome, says) in [
        ("wish", Some("The answer of step `sort` comes to `wish`.\n")),
        ("bug", None),
    ] {
        let said = Step::Explained {
            text: "It rounds twice.".to_owned(),
            outcome: StepOutcome::parse(outcome).ok(),
            said: None,
        };
        let mut record = record(vec![], true);
        record.progress.run = after(pipeline.clone(), said);
        assert_eq!(said_at_the_end(&record).as_deref(), says, "{outcome}");
    }
}

#[test]
fn a_person_whose_answer_the_run_has_is_not_asked_again() {
    let mut record = record(vec![], true);
    record.progress.run = waiting(Some("Which rate?"));
    record.told = true;
    let asked = what_is_asked(&record).unwrap();
    assert!(asked.contains("Which rate?"), "{asked}");
    record.remote_answer = Some(RemoteAnswer {
        turn: record.progress.run.asked(),
        text: "A zero rate.".to_owned(),
    });
    assert_eq!(what_is_asked(&record), None);
}

#[test]
fn a_person_is_asked_nothing_before_what_they_are_to_answer_is_known_to_be_on_the_item() {
    for (instead, noted, missing) in [
        (None, None, "answer"),
        (None, Some(1), "question"),
        (Some("Which rate?"), None, "question"),
    ] {
        let mut record = record(vec![], true);
        record.progress.run = waiting(instead);
        record.noted_answer = noted;
        assert_eq!(
            what_is_asked(&record).unwrap(),
            format!(
                "The server has not confirmed that the {missing} is on the item, so nothing is asked \
                 of you yet. yw run resume r-0123456789ab puts it there and asks you.\n"
            )
        );
    }
}
