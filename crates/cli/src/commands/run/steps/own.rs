//! The steps a run takes itself, beside those its agents take.

use std::fmt::Write as _;

use yw_domain::run::RunState;
use yw_domain::run::step::{
    NoReview, OnRequest, ReviewDecision, ReviewSaid, RunStepBody, StepLine, StepText,
};
use yw_run::{Decision, Expect, Failure, LookedOver, Review, ReviewRequest, Run, State, ToldStep};

use super::super::journal::record::Record;

/// The steps the run itself took from `before` to `now`: what its checks said, what the person who
/// runs it said, what its reviewer decided and found, where it stands, what its agent asked that
/// person, and that the agent ended before its answer.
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
    let request = is.review_request().map(ReviewRequest::said);
    let said = is.heard().iter().chain(is.told()).chain(request);
    steps.extend(
        said.filter(|said| !was.is_some_and(|was| was.knows(&said.key)))
            .map(|said| RunStepBody::Told {
                text: StepText::of(said.text.as_str()),
                pictures: said.pictures.clone(),
                wish: said.wish.clone(),
            }),
    );
    if before.is_some_and(|before| before.progress.replies != now.progress.replies) {
        let reply = StepText::said(&now.progress.reply);
        steps.extend(reply.map(|text| RunStepBody::Said { text, review: None }));
    }
    if before.is_some_and(|before| before.progress.reviews != now.progress.reviews) {
        steps.extend(last_review(was, is).map(|review| {
            let on_request = before.and_then(on_request);
            reviewed(review, on_request)
        }));
    }
    if was.and_then(Run::review_request).is_some()
        && let Some(why) = is.looked_over().and_then(not_reviewed)
    {
        steps.push(RunStepBody::NotReviewed { why });
    }
    let stands = |record: &Record| {
        let round = record.progress.run.fixes().saturating_add(1);
        (record.known_state(), round)
    };
    let (state, round) = stands(now);
    let awaits = |run: &Run| run.awaits_agents().is_some();
    let is_taken_over = was.is_some_and(awaits) && !awaits(is);
    // While a run that answered hands its item over, or its work waits for other agents, no agent begins
    // anything.
    if !now.hands_over()
        && !awaits(is)
        && (is_taken_over || before.map(stands) != Some((state, round)))
    {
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

/// The review that a reviewer just made of the run, which was `was` before it: the one its person asked
/// for when that was under way, and otherwise the one of its pipeline.
fn last_review<'a>(was: Option<&Run>, is: &'a Run) -> Option<&'a Review> {
    if was.and_then(Run::review_request).is_none() {
        return is.review();
    }
    match is.looked_over()? {
        LookedOver::Judged(review) => Some(review),
        LookedOver::Failed(_) | LookedOver::Stopped => None,
    }
}

/// What tells the review that the person of the run in `before` asked for from those of its pipeline; none
/// when none was under way.
fn on_request(before: &Record) -> Option<OnRequest> {
    before.progress.run.review_request()?;
    let unshown = before.look.as_ref().is_some_and(|look| look.unshown);
    Some(OnRequest { unshown })
}

/// Why a review that was asked for ended without a decision; none when it has one.
fn not_reviewed(ended: &LookedOver) -> Option<NoReview> {
    let failure = match ended {
        LookedOver::Judged(_) => return None,
        LookedOver::Stopped => return Some(NoReview::Stopped),
        LookedOver::Failed(failure) => failure,
    };
    Some(match failure {
        Failure::Limit(_) => NoReview::Limit,
        Failure::ReviewerChangedTheWork => NoReview::WorkChanged,
        Failure::NoRoundsLeft
        | Failure::WorkChanged(_)
        | Failure::AgentFailed
        | Failure::Broken(_) => NoReview::Failed,
    })
}

/// A review as a step: whole in its words, for whoever shows nothing else of it, and as much of it as
/// a step keeps in its parts.
fn reviewed(review: &Review, on_request: Option<OnRequest>) -> RunStepBody {
    let (decision, words) = match review.decision() {
        Decision::Approve => (ReviewDecision::Approve, "Approved."),
        Decision::Revise => (ReviewDecision::Revise, "Asked for changes."),
    };
    let found = review.findings();
    let mut text = words.to_owned();
    if found.is_empty() {
        text.push_str(" It found nothing to change.");
    } else {
        text.push('\n');
        for finding in found {
            let _ = write!(text, "\n- {finding}");
        }
    }
    let found = found.iter().map(|finding| {
        let problem = finding.problem.trim();
        (finding.file.clone(), finding.line, problem)
    });
    let said = ReviewSaid::of(decision, found);
    RunStepBody::Said {
        text: StepText::of(&text),
        review: Some(match on_request {
            Some(on_request) => said.on_request(on_request),
            None => said,
        }),
    }
}

/// The program at work in `state`.
fn program(state: RunState, record: &Record) -> Option<StepLine> {
    let policy = record.policy.as_ref()?;
    match state {
        RunState::Implementing => StepLine::of(&policy.implementer),
        RunState::Reviewing => {
            let asked_for = record.look.as_ref();
            StepLine::of(asked_for.map_or(&policy.reviewer, |look| &look.reviewer))
        }
        RunState::Preparing
        | RunState::Checking
        | RunState::Rechecking
        | RunState::Publishing
        | RunState::WaitingForCi
        | RunState::WaitingForAnswer
        | RunState::WaitingForPerson
        | RunState::Merged
        | RunState::Rejected
        | RunState::Answered
        | RunState::Failed
        | RunState::Stopped => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use yw_client::private_file::Principal;
    use yw_domain::item::SendingKey;
    use yw_domain::run::RunState;
    use yw_domain::run::pipeline::PipelineName;
    use yw_domain::run::questions::Questions;
    use yw_domain::run::step::{HelperEnd, NoReview, RunStepBody, StepId, StepLine, StepText};
    use yw_domain::run::wishes::{ChosenAgents, WordsWish};
    use yw_domain::run::words::{RunWords, SaidToRun, WordPictures};
    use yw_run::{
        Decision, Failure, Finding, GoesOnIn, Limit, Review, Run, RunKey, Spent, Step, StepSink,
        ToldStep,
    };
    use yw_run_local::RunFile;

    use super::{Record, own_steps};
    use crate::commands::run::journal::Journal;
    use crate::commands::run::journal::record::{CiOutcome, Policy};
    use crate::commands::run::sample::{
        answered, asked_to_look, checked, place, published, record, request,
    };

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
            review: None,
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
            wish: None,
        };
        let asked = Questions::approval(&PipelineName::parse("fee").unwrap());
        let all_its_time = Spent::time(time::Duration::HOUR);
        let failure = Failure::Broken("the commit failed".to_owned());
        for (step, spent, was_heard) in [
            (answer(None), Spent::default(), true),
            // Its person said something meanwhile, and the step is done again.
            (answer(Some(Box::new(words))), Spent::default(), true),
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
    fn words_a_run_heard_are_told_with_what_was_asked_for_with_them() {
        let before = answering(false);
        let wish = WordsWish::new(true, None).ok();
        let heard = Step::Explained {
            text: "Each line is rounded by itself.".to_owned(),
            said: Some(Box::new(SaidToRun {
                key: SendingKey::parse("w-1").unwrap(),
                text: RunWords::parse("Name the files.").unwrap(),
                pictures: WordPictures::default(),
                wish: wish.clone(),
            })),
        };
        let mut now = before.clone();
        now.progress.run = now.progress.run.after(heard, Spent::default()).unwrap();
        let told = RunStepBody::Told {
            text: StepText::of("Name the files."),
            pictures: WordPictures::default(),
            wish,
        };
        let steps = own_steps(Some(&before), &now);
        assert!(steps.iter().any(|step| step.body == told), "{steps:?}");
    }

    fn policy(implementer: &str) -> Policy {
        let file = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
        Policy {
            settings: RunFile::parse(file).unwrap().settings,
            base_chosen: false,
            implementer: implementer.to_owned(),
            reviewer: "Second Reader".to_owned(),
            isolations: BTreeMap::new(),
        }
    }

    #[test]
    fn who_works_is_told_once_the_agent_that_was_chosen_has_the_work() {
        let mut at_checks = record(vec![Step::Implemented], true);
        at_checks.policy = Some(policy("First Agent"));
        let said = Step::Told(SaidToRun {
            key: SendingKey::parse("w-1").unwrap(),
            text: RunWords::parse("Go on.").unwrap(),
            pictures: WordPictures::default(),
            wish: WordsWish::new(false, Some(ChosenAgents { profile: None })).ok(),
        });
        let mut heard = at_checks.clone();
        heard.progress.run = heard.progress.run.after(said, Spent::default()).unwrap();
        let mut handed_over = heard.clone();
        handed_over.policy = Some(policy("Second Agent"));
        handed_over.progress.run.wish_is_done(GoesOnIn::NewSession);

        let entered = |before: &Record, now: &Record| {
            let steps = own_steps(Some(before), now).into_iter();
            steps
                .filter_map(|step| {
                    let RunStepBody::Entered { program, .. } = step.body else {
                        return None;
                    };
                    Some(program)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(entered(&at_checks, &heard), [], "nobody has it yet");
        assert_eq!(
            entered(&heard, &handed_over),
            [StepLine::of("Second Agent")]
        );
    }

    /// A review that decided `decision` and found as many things.
    fn review(decision: Decision, found: u32) -> Step {
        let finding = |line| Finding {
            file: "src/refund.rs".parse().unwrap(),
            line,
            problem: "The fee is kept.\n".to_owned(),
        };
        Step::Reviewed(Review::new(decision, (1..=found).map(finding).collect()).unwrap())
    }

    #[test]
    fn what_a_review_decided_and_found_is_told_before_where_that_leads() {
        let reviewed = |steps: Vec<Step>, reviews| {
            let work = vec![Step::Implemented, checked(&[true])];
            let mut record = record([work, steps].concat(), true);
            record.progress.reviews = reviews;
            record
        };
        let before = reviewed(vec![], 0);
        let one = "- `src/refund.rs:1`: The fee is kept.";
        for (decision, found, words, decided, kept, left_out) in [
            (
                Decision::Revise,
                101,
                format!("Asked for changes.\n\n{one}\n- `src/refund.rs:2`: "),
                "revise",
                100,
                1,
            ),
            (
                Decision::Approve,
                1,
                format!("Approved.\n\n{one}"),
                "approve",
                1,
                0,
            ),
            (
                Decision::Approve,
                0,
                "Approved. It found nothing to change.".to_owned(),
                "approve",
                0,
                0,
            ),
        ] {
            let now = reviewed(vec![review(decision, found)], 1);
            let steps = own_steps(Some(&before), &now);
            let [said, entered] = &steps[..] else {
                panic!("{steps:?}")
            };
            assert!(matches!(entered.body, RunStepBody::Entered { .. }));
            let RunStepBody::Said { text, review } = &said.body else {
                panic!("{said:?}")
            };
            assert!(text.start().starts_with(&words), "{}", text.start());
            let review = serde_json::to_value(review).unwrap();
            assert_eq!(review["decision"], decided);
            let findings = review["findings"].as_array().unwrap();
            assert_eq!(findings.len(), kept);
            assert_eq!(review["left_out"].as_u64().unwrap_or_default(), left_out);
            if let Some(first) = findings.first() {
                let told = json!({"path": "src/refund.rs", "line": 1, "text": {"start": "The fee is kept."}});
                assert_eq!(*first, told);
            }
        }
    }

    /// A published run, whose pipeline has the reviewer `Second Reader`.
    fn waiting() -> Record {
        let mut waiting = published(CiOutcome::Accepted, false);
        waiting.policy = Some(policy("Some Agent"));
        waiting
    }

    #[test]
    fn a_review_that_was_asked_for_is_told_once_with_its_wish_and_who_looks() {
        let (waits, asked) = (waiting(), asked_to_look(waiting(), vec![]));
        let request = SaidToRun::from(request(None));
        let told = RunStepBody::Told {
            text: StepText::of(request.text.as_str()),
            pictures: WordPictures::default(),
            wish: request.wish,
        };
        let looks = asked_to_look(waiting(), vec![Step::Prepared(place())]);
        let steps = own_steps(Some(&waits), &asked);
        assert_eq!(steps.first().map(|step| &step.body), Some(&told));
        let steps = own_steps(Some(&asked), &looks);
        let [entered] = &steps[..] else {
            panic!("{steps:?}")
        };
        let by_the_one_who_looks = RunStepBody::Entered {
            state: RunState::Reviewing,
            round: 1,
            program: StepLine::of("Reader"),
        };
        assert_eq!(entered.body, by_the_one_who_looks);
    }

    #[test]
    fn a_review_on_request_is_told_as_one_by_what_it_found_and_not_by_the_review_before_it() {
        let before = asked_to_look(waiting(), vec![Step::Prepared(place())]);
        let mut now = before.clone();
        let revise = review(Decision::Revise, 1);
        now.progress.run = now.progress.run.after(revise, Spent::default()).unwrap();
        now.progress.reviews += 1;
        let steps = own_steps(Some(&before), &now);
        let RunStepBody::Said { text, review } = &steps[0].body else {
            panic!("{steps:?}")
        };
        assert!(text.start().starts_with("Asked for changes."), "{steps:?}");
        let review = serde_json::to_value(review).unwrap();
        assert_eq!(review["on_request"], json!({"unshown": true}));
    }

    #[test]
    fn a_review_that_ended_without_a_decision_is_told_with_the_reason_before_where_the_run_stands()
    {
        let failed = |failure| Step::Failed(failure);
        for (end, why) in [
            (Step::Stopped, NoReview::Stopped),
            (failed(Failure::Limit(Limit::RoleTime)), NoReview::Limit),
            (
                failed(Failure::ReviewerChangedTheWork),
                NoReview::WorkChanged,
            ),
            (
                failed(Failure::WorkChanged("a file".to_owned())),
                NoReview::Failed,
            ),
            (failed(Failure::AgentFailed), NoReview::Failed),
            (
                failed(Failure::Broken("no disk".to_owned())),
                NoReview::Failed,
            ),
        ] {
            let before = asked_to_look(waiting(), vec![Step::Prepared(place())]);
            let mut now = before.clone();
            now.progress.run = now.progress.run.after(end, Spent::default()).unwrap();
            let steps = own_steps(Some(&before), &now);
            let [ended, entered] = &steps[..] else {
                panic!("{steps:?}")
            };
            assert_eq!(ended.body, RunStepBody::NotReviewed { why });
            assert!(matches!(entered.body, RunStepBody::Entered { .. }));
            assert_eq!(own_steps(Some(&now), &now), []);
        }
    }

    #[test]
    fn a_review_that_says_the_same_again_is_told_again_and_each_is_told_once() {
        let round = || {
            vec![
                Step::Implemented,
                checked(&[true]),
                review(Decision::Revise, 1),
            ]
        };
        let [mut first, mut second] =
            [round(), [round(), round()].concat()].map(|steps| record(steps, true));
        first.progress.reviews = 1;
        second.progress.reviews = 2;
        let begun = record(vec![], true);
        for (before, now, told) in [
            (&begun, &first, 1),
            (&first, &second, 1),
            (&second, &second, 0),
        ] {
            let steps = own_steps(Some(before), now);
            let is_review = |step: &&ToldStep| matches!(&step.body, RunStepBody::Said { review, .. } if review.is_some());
            assert_eq!(steps.iter().filter(is_review).count(), told, "{steps:?}");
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
