//! The steps a run takes itself, beside those its agents take.

use yw_domain::run::RunState;
use yw_domain::run::step::{RunStepBody, StepLine, StepText};
use yw_run::{Expect, Run, State, ToldStep};

use super::super::journal::record::Record;

/// The steps the run itself took from `before` to `now`: what its checks said, what the person who
/// runs it said, where it stands, what its agent asked that person, and that the agent ended before
/// its answer.
pub(super) fn own_steps(before: Option<&Record>, now: &Record) -> Vec<ToldStep> {
    let (was, is) = (before.map(|record| &record.progress.run), &now.progress.run);
    let mut steps = Vec::new();
    if let Some(checks) = is
        .last_checks()
        .filter(|checks| was.and_then(Run::last_checks) != Some(checks))
    {
        steps.extend(checks.all().iter().filter_map(|check| {
            Some(RunStepBody::Checked {
                name: StepLine::of(&check.name)?,
                passed: check.passed,
                had_to_fail: check.expect == Expect::Fail,
                output: StepText::of(&check.output),
                whole: check.whole,
            })
        }));
    }
    let said = is.heard().iter().chain(is.told());
    steps.extend(
        said.filter(|said| !was.is_some_and(|was| was.knows(&said.key)))
            .map(|said| RunStepBody::Told {
                text: StepText::of(said.text.as_str()),
            }),
    );
    if was.is_some_and(|was| has_done_its_turn(was, is)) {
        let reply = StepText::said(&now.progress.reply);
        steps.extend(reply.map(|text| RunStepBody::Said { text }));
    }
    let stands = |run: &Run| (run.state().plain(), run.fixes().saturating_add(1));
    let (state, round) = stands(is);
    if was.map(stands) != Some((state, round)) {
        steps.push(RunStepBody::Entered {
            state,
            round,
            program: program(state, now),
        });
        if let State::WaitingForAnswer(questions) = is.state() {
            steps.extend(questions.all().iter().map(|question| RunStepBody::Asked {
                text: StepText::of(&question.to_string()),
            }));
        }
    } else if was.is_some_and(|was| is.cuts() > was.cuts()) {
        steps.push(RunStepBody::CutOff);
    }
    let told = |body| ToldStep { agent: None, body };
    steps.into_iter().map(told).collect()
}

/// Whether the agent at work in `was` said what it did, and asked nothing: its work is checked in
/// `is`, or it left the pull request as it was.
fn has_done_its_turn(was: &Run, is: &Run) -> bool {
    matches!(was.state(), State::Implementing(_))
        && match is.state() {
            State::Checking => true,
            State::WaitingForPerson(_) => is.unfinished().is_none(),
            _ => false,
        }
}

/// The program at work in `state`.
fn program(state: RunState, record: &Record) -> Option<StepLine> {
    let policy = record.policy.as_ref()?;
    match state {
        RunState::Implementing => StepLine::of(&policy.implementer),
        RunState::Reviewing => StepLine::of(&policy.reviewer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use yw_client::private_file::Principal;
    use yw_domain::run::step::{HelperEnd, RunStepBody, StepId, StepLine, StepText};
    use yw_run::{RunKey, Step, StepSink, ToldStep};

    use crate::commands::run::journal::Journal;
    use crate::commands::run::sample::{checked, record};

    #[test]
    fn an_agent_that_broke_off_leaves_no_helper_at_work_and_says_that_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        journal.write(&record(vec![], true)).unwrap();
        let helper = StepId::parse("h-1").unwrap();
        journal.steps().told(ToldStep {
            agent: None,
            body: RunStepBody::HelperStarted {
                helper: helper.clone(),
                call: None,
                role: StepLine::of("Explore").unwrap(),
                title: StepLine::of("Find the rounding").unwrap(),
                task: StepText::of("Name the file."),
            },
        });
        let ended = RunStepBody::HelperEnded {
            helper,
            state: HelperEnd::Stopped,
            summary: None,
        };
        let mut before = 2;
        for (cuts, told) in [
            (1, vec![ended, RunStepBody::CutOff]),
            (2, vec![RunStepBody::CutOff]),
            (2, vec![]),
        ] {
            let cut = record(vec![Step::CutOff; cuts], true);
            journal.write(&cut).unwrap();
            let steps = journal.steps().after(before, 99, u64::MAX).unwrap();
            before = steps.last().map_or(before, |step| step.seq);
            let bodies: Vec<_> = steps.into_iter().map(|step| step.body).collect();
            assert_eq!(bodies, told, "{cuts}");
        }
    }

    #[test]
    fn what_another_process_wrote_of_the_run_meanwhile_is_not_told_again() {
        let dir = tempfile::tempdir().unwrap();
        let journal = || {
            let key = RunKey::parse("r-0123456789ab").unwrap();
            Journal::of(dir.path(), &key, Principal::from_env(&|_| None))
        };
        let begun = record(vec![], true);
        let reviewed = record(vec![Step::Implemented, checked(&[true])], true);
        let (first, second) = (journal(), journal());
        let mut told = Vec::new();
        for (process, record) in [(&first, &begun), (&second, &reviewed), (&first, &reviewed)] {
            let _driving = process.drive().unwrap().unwrap();
            process.write(record).unwrap();
            told.push(process.steps().after(0, 99, u64::MAX).unwrap());
        }
        assert!(told[0].len() < told[1].len(), "{told:?}");
        assert_eq!(told[1], told[2]);
    }
}
