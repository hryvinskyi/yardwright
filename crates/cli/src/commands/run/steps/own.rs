//! The steps a run takes itself, beside those its agents take.

use yw_domain::run::RunState;
use yw_domain::run::step::{RunStepBody, StepLine, StepText};
use yw_domain::run::words::WordPictures;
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
                pictures: WordPictures::default(),
            }),
    );
    if before.is_some_and(|before| before.progress.replies != now.progress.replies) {
        let reply = StepText::said(&now.progress.reply);
        steps.extend(reply.map(|text| RunStepBody::Said { text }));
    }
    let stands = |record: &Record| {
        let round = record.progress.run.fixes().saturating_add(1);
        (record.known_state(), round)
    };
    let (state, round) = stands(now);
    // While a run that answered hands its item over, no agent begins anything.
    if !now.hands_over() && before.map(stands) != Some((state, round)) {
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
    use serde_json::json;
    use yw_client::private_file::Principal;
    use yw_domain::item::SendingKey;
    use yw_domain::run::RunState;
    use yw_domain::run::pipeline::PipelineName;
    use yw_domain::run::questions::Questions;
    use yw_domain::run::step::{HelperEnd, RunStepBody, StepId, StepLine, StepText};
    use yw_domain::run::words::{RunWords, SaidToRun, WordPictures};
    use yw_run::{Failure, Run, RunKey, Spent, Step, StepSink, ToldStep};

    use super::{Record, own_steps};
    use crate::commands::run::journal::Journal;
    use crate::commands::run::sample::{answered, checked, record};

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
    fn a_run_is_not_told_to_have_answered_before_its_item_is_handed_over() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        let over = RunStepBody::Entered {
            state: RunState::Answered,
            round: 1,
            program: None,
        };
        for (is_handed_over, told) in [(false, vec![]), (true, vec![over])] {
            journal.write(&answered(is_handed_over)).unwrap();
            let steps = journal.steps().after(0, 99, u64::MAX).unwrap();
            let bodies: Vec<_> = steps.into_iter().map(|step| step.body).collect();
            assert_eq!(bodies, told);
        }
    }

    /// What the agent tells its person beside each of its answers.
    const REPLY: &str = "I could not look at the ledger.";

    /// A run that is to answer twice, have the second answer approved where it `asks`, and then end.
    fn answering(asks: bool) -> Record {
        let answer =
            |name: &str| json!({"name": name, "does": "answer", "instructions": "Say it."});
        let mut described = vec![answer("look"), answer("plan")];
        if asks {
            described.push(json!({"name": "agreed", "does": "approval"}));
        }
        let pipeline = json!({"name": "research", "title": "Answers", "steps": described});
        let mut answering = record(vec![], true);
        let run = &answering.progress.run;
        let place = run.workplace().unwrap().clone();
        answering.progress.run = Run::new(run.key().clone(), run.item(), run.limits())
            .following(serde_json::from_value(pipeline).unwrap())
            .after(Step::Prepared(place), Spent::default())
            .unwrap();
        answering
    }

    /// How often [`REPLY`] is told when a run goes from `before` to `now`.
    fn told_replies(before: &Record, now: &Record) -> usize {
        let said = RunStepBody::Said {
            text: StepText::of(REPLY),
        };
        let steps = own_steps(Some(before), now);
        steps.iter().filter(|step| step.body == said).count()
    }

    #[test]
    fn what_an_agent_says_beside_its_work_is_told_once_wherever_the_run_goes_from_there() {
        let mut before = answering(true);
        // A reply repeats the words of the one before: that it was said again still shows.
        before.progress.reply = REPLY.to_owned();
        let answer = |said| Step::Explained {
            text: "Each line is rounded by itself.".to_owned(),
            said,
        };
        let words = SaidToRun {
            key: SendingKey::parse("w-1").unwrap(),
            text: RunWords::parse("Name the files.").unwrap(),
            pictures: WordPictures::default(),
        };
        let asked = Questions::approval(&PipelineName::parse("fee").unwrap());
        let all_its_time = Spent::time(time::Duration::HOUR);
        let failure = Failure::Broken("the commit failed".to_owned());
        for (step, spent, was_heard) in [
            (answer(None), Spent::default(), true),
            // Its person said something meanwhile, and the step is done again.
            (answer(Some(words)), Spent::default(), true),
            (answer(None), all_its_time, true),
            (Step::Failed(failure), Spent::default(), true),
            (Step::Asked(asked), Spent::default(), false),
            (Step::CutOff, Spent::default(), false),
            (Step::Stopped, Spent::default(), false),
            (Step::CutOff, all_its_time, false),
        ] {
            let mut now = before.clone();
            now.progress.run = now.progress.run.after(step, spent).unwrap();
            now.progress.replies += u32::from(was_heard);
            let stands = now.progress.run.state();
            assert_eq!(
                told_replies(&before, &now),
                usize::from(was_heard),
                "{stands:?}"
            );
            assert_eq!(told_replies(&now, &now), 0, "{stands:?}");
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
