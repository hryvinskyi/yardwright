//! The steps a run takes itself, beside those its agents take.

use yw_domain::run::RunState;
use yw_domain::run::step::{RunStepBody, StepLine, StepText};
use yw_run::{Expect, Failure, Run, State, ToldStep};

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
    if before.is_some_and(|before| has_done_its_turn(before, now)) {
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

/// Whether the agent at work in `was` said what it did, and asked nothing: its work is checked in
/// `is`, it left the pull request as it was, or its answer stands and the run left the step. A turn
/// that asked, was cut off or was given back leaves the run on the step it was on. A run that a limit
/// ended keeps no step: that its agent was heard first shows by words it had not said before.
fn has_done_its_turn(before: &Record, now: &Record) -> bool {
    let (was, is) = (&before.progress.run, &now.progress.run);
    matches!(was.state(), State::Implementing(_))
        && match is.state() {
            State::Checking | State::Answered => true,
            State::WaitingForPerson(_) => is.unfinished().is_none(),
            State::Implementing(_) | State::WaitingForAnswer(_) => is.step_now() != was.step_now(),
            State::Failed(Failure::Limit(_)) => before.progress.reply != now.progress.reply,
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
    use serde_json::json;
    use yw_client::private_file::Principal;
    use yw_domain::item::SendingKey;
    use yw_domain::run::RunState;
    use yw_domain::run::pipeline::PipelineName;
    use yw_domain::run::questions::Questions;
    use yw_domain::run::step::{HelperEnd, RunStepBody, StepId, StepLine, StepText};
    use yw_domain::run::words::{RunWords, SaidToRun};
    use yw_run::{Run, RunKey, Spent, Step, StepSink, ToldStep};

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

    /// How often it is told when a run that is [`answering`] takes each of `steps`.
    fn replies(asks: bool, steps: Vec<Step>) -> Vec<usize> {
        let mut before = answering(asks);
        before.progress.reply = REPLY.to_owned();
        let mut told = Vec::new();
        for step in steps {
            let mut now = before.clone();
            now.progress.run = now.progress.run.after(step, Spent::default()).unwrap();
            told.push(told_replies(&before, &now));
            before = now;
        }
        told
    }

    #[test]
    fn what_an_agent_says_beside_an_answer_is_told_once_for_each_time_the_step_was_done() {
        let explained = || Step::Explained {
            text: "Each line is rounded by itself.".to_owned(),
            said: None,
        };
        let given_back = Step::Explained {
            text: "Each line is rounded by itself.".to_owned(),
            said: Some(SaidToRun {
                key: SendingKey::parse("w-1").unwrap(),
                text: RunWords::parse("Name the files.").unwrap(),
            }),
        };
        let asked = Questions::approval(&PipelineName::parse("fee").unwrap());
        let answered = |words: &str| Step::Answered(words.to_owned());
        let (steps, told): (Vec<_>, Vec<_>) = [
            // It goes on to the next step.
            (explained(), 1),
            (Step::Asked(asked), 0),
            (answered("The card's."), 0),
            (Step::CutOff, 0),
            (given_back, 0),
            // It asks for the approval.
            (explained(), 1),
            (answered("Name the lines too."), 0),
            (explained(), 1),
            (answered("Approve"), 0),
        ]
        .into_iter()
        .unzip();
        assert_eq!(replies(true, steps), told);
        // It ends with the answer.
        assert_eq!(replies(false, vec![explained(), explained()]), [1, 1]);
        let stopped = vec![explained(), Step::Stopped];
        assert_eq!(replies(false, stopped), [1, 0]);
    }

    #[test]
    fn what_an_agent_says_beside_the_answer_that_used_up_the_limits_is_told() {
        let mut before = answering(true);
        let mut now = before.clone();
        let answer = Step::Explained {
            text: "Each line is rounded by itself.".to_owned(),
            said: None,
        };
        let all_its_time = Spent::time(time::Duration::HOUR);
        now.progress.run = now.progress.run.after(answer, all_its_time).unwrap();
        assert!(!now.progress.run.state().is_open());
        now.progress.reply = REPLY.to_owned();
        assert_eq!(told_replies(&before, &now), 1);
        // The limit ended the agent before it was heard: these are its words of an earlier turn.
        before.progress.reply = REPLY.to_owned();
        assert_eq!(told_replies(&before, &now), 0);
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
