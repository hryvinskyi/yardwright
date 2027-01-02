//! Runs as a journal holds them, for the tests of what is told of them.

use std::collections::BTreeMap;
use std::iter;
use std::path::Path;
use std::process::Command;

use serde_json::json;
use time::OffsetDateTime;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::SendingKey;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::pipeline::StepOutcome;
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::start_point::{Agreed, FromPull, PullWay};
use yw_domain::run::turns::{FilesWentBack, GoBack};
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_domain::run::words::{RunWords, SaidToRun, WordPictures};
use yw_run::{
    BackRequest, Check, Checks, Decision, Expect, FilesOf, GoingBack, Limits, LookOver, Pipeline,
    PublicationPhase, PutBack, Review, ReviewRequest, Run, RunKey, Spent, StartCommit, Step,
    Worked, Workplace,
};
use yw_run_local::{Landed, RunFile};

use super::journal::record::{Beginning, CiOutcome, CiRecord, Policy, PullThen, Record};

/// Makes two clones, `widgets` and `gadgets`, in the directory `at`.
pub(super) fn clones(at: &Path) {
    for clone in ["widgets", "gadgets"] {
        let mut git = Command::new("git");
        let made = git.args(["init", "-q"]).arg(at.join(clone)).status();
        assert!(made.unwrap().success());
    }
}

/// Makes the branch `name` in this `clone`, with a commit.
pub(super) fn has_branch(clone: &Path, name: &str) {
    let who = ["user.name=Alice", "user.email=alice@example.com"];
    let commit = ["commit", "-q", "--allow-empty", "-m", "Work"];
    for args in [&["checkout", "-q", "-b", name][..], &commit] {
        let mut git = Command::new("git");
        let git = git.arg("-C").arg(clone);
        let git = git.args(who.iter().flat_map(|its| ["-c", its]));
        let done = git.args(["-c", "commit.gpgsign=false"]).args(args).status();
        assert!(done.unwrap().success());
    }
}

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
        outcome: None,
        said: None,
    };
    let new = new_run().following(pipeline);
    let mut record = record_of(new, place(), "widgets", vec![said], true);
    record.told = told;
    record
}

/// A run whose first answer came to `outcome`. Only a bug is worked on; anything else is answered, and the run
/// is over with that.
pub(super) fn sorted(outcome: &str) -> Record {
    let for_bugs =
        |name: &str, does: &str| json!({"name": name, "does": does, "when": {"triage": ["bug"]}});
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "sorted", "title": "Sorted first",
        "steps": [
            {
                "name": "triage", "does": "answer", "instructions": "Say what it is.",
                "outcomes": ["bug", "question"],
            },
            for_bugs("fix", "work"), for_bugs("checks", "checks"),
        ],
    }))
    .unwrap();
    let said = Step::Explained {
        text: "Each line is rounded by itself.".to_owned(),
        outcome: Some(StepOutcome::parse(outcome).unwrap()),
        said: None,
    };
    record_of(
        new_run().following(pipeline),
        place(),
        "widgets",
        vec![said],
        true,
    )
}

/// The record of a run whose pull request waits for its person. A wait for the forge's checks ended as
/// `outcome` says, and the text there is one of an earlier commit when it is `text_due`.
pub(super) fn published(outcome: CiOutcome, text_due: bool) -> Record {
    let pull = PrRef::parse("acme/widgets#7").unwrap();
    let steps = vec![
        Step::Implemented,
        checked(&[true]),
        Step::Reviewed(Review::new(Decision::Approve, Vec::new()).unwrap()),
        Step::Published(pull.clone()),
    ];
    let head = "b".repeat(40);
    let target = json!({
        "run": "r-0123456789ab", "repository": "acme/widgets", "base": "main",
        "branch": "alice/1-work", "head": head, "items": [1], "issues": [], "checks": 1,
    });
    let mut record = record(steps, true);
    record.ci = Some(CiRecord {
        outcome: Some(outcome),
        ..CiRecord::of(CommitSha::parse(&head).unwrap())
    });
    record.publication = serde_json::from_value(json!({
        "target": target, "phase": {"found": {"pull": pull, "created": true}},
    }))
    .unwrap();
    if text_due {
        record.text_of = vec![serde_json::from_value(target).unwrap()];
    }
    record
}

/// The record of a run that goes on in a pull request which was open before it, showed nothing there and
/// waits for its person.
pub(super) fn begun_in_a_pull() -> Record {
    let mut record = published(CiOutcome::Accepted, false);
    let pull = PrRef::parse("acme/widgets#7").unwrap();
    let attempt = record.publication.as_mut().unwrap();
    let place = Workplace {
        from: Some(StartCommit::Shown(attempt.target.head.clone())),
        ..place()
    };
    attempt.phase = PublicationPhase::BeganIn { pull: pull.clone() };
    let place = Box::new(place);
    let steps = [Step::AssignedIn { place, pull }, Step::Stopped];
    let ended = |run: Run, step| run.after(step, Spent::default()).unwrap();
    record.progress.run = steps.into_iter().fold(new_run(), ended);
    record.ci = None;
    record
}

/// The pull request of [`begun_in_a_pull`], as a run is asked to go on in it.
pub(super) fn asked_for_in_a_pull() -> Beginning {
    Beginning::Pull(PullThen {
        asked: FromPull {
            pr: PrRef::parse("acme/widgets#7").unwrap(),
            head: CommitSha::parse(&"b".repeat(40)).unwrap(),
            way: PullWay::GoOn,
            agreed: Agreed::default(),
        },
        branch: BranchName::parse("alice/1-work").unwrap(),
        from_fork: false,
        fork_run: None,
        in_its_base: false,
        title: "Round the rates".to_owned(),
        text: "Half a cent is lost.".to_owned(),
    })
}

/// The same `record` of a run that began by the settings of `file`.
pub(super) fn with_settings(mut record: Record, file: &str) -> Record {
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    let settings = RunFile::parse(&format!("{file}\n{checks}"))
        .unwrap()
        .settings;
    record.policy = Some(Policy {
        settings,
        base_chosen: false,
        implementer: "Some Agent".to_owned(),
        reviewer: "Some Agent".to_owned(),
        isolations: BTreeMap::new(),
        extensions: Vec::new(),
    });
    record
}

/// What a person says who asks for a review by the reviewer of the `chosen` agents.
pub(super) fn request(chosen: Option<ChosenAgents>) -> ReviewRequest {
    let said = SaidToRun {
        key: SendingKey::parse("w-9").unwrap(),
        text: RunWords::parse("Look at the rounding.").unwrap(),
        pictures: WordPictures::default(),
        wish: Some(WordsWish::for_review(chosen)),
    };
    ReviewRequest::try_from(said).unwrap()
}

/// The `record` of a run whose pull request waits, once the reviewer `Reader` was asked to look at it and
/// `steps` came after that. The branch holds work that the pull request does not show.
pub(super) fn asked_to_look(mut record: Record, steps: Vec<Step>) -> Record {
    let place = record.progress.run.workplace().unwrap().clone();
    let [shown, at] = ["d", "e"].map(|digit| CommitSha::parse(&digit.repeat(40)).unwrap());
    record.begin_look("Reader", &shown, at);
    let request = request(None);
    let asked = Step::LookOver(Box::new(LookOver { place, request }));
    for step in iter::once(asked).chain(steps) {
        let next = record.progress.run.after(step, Spent::default());
        record.progress.run = next.unwrap();
    }
    record
}

/// The words `text` sent under `key`, with the wish to go `back` or with none.
pub(super) fn said(key: &str, text: &str, back: Option<GoBack>) -> SaidToRun {
    SaidToRun {
        key: SendingKey::parse(key).unwrap(),
        text: RunWords::parse(text).unwrap(),
        pictures: WordPictures::default(),
        wish: back.map(WordsWish::to_go_back),
    }
}

/// What the agent of a run did that ended its turn `number`, in the session `session`, with this `account`.
pub(super) fn worked(number: usize, session: u32, account: &str) -> Worked {
    let commit = |number: usize| CommitSha::parse(&format!("{number:040x}")).unwrap();
    Worked {
        session: SessionNumber::new(session).unwrap(),
        from: commit(number - 1),
        to: commit(number),
        account: account.to_owned(),
        at: OffsetDateTime::UNIX_EPOCH,
    }
}

/// The `record` of a run at work, once its agent ended a turn in each of these sessions, with this account.
/// Its person said something between two of them.
pub(super) fn after_turns(mut record: Record, turns: &[(u32, &str)]) -> Record {
    for (index, (session, account)) in turns.iter().enumerate() {
        if index > 0 {
            let more = Step::Told(said(&format!("w-{index}"), "Do more.", None));
            let run = &record.progress.run;
            record.progress.run = run.after(more, Spent::default()).unwrap();
        }
        let (worked, spent) = (worked(index + 1, *session, account), Spent::default());
        let run = &record.progress.run;
        record.progress.run = run.after_agent(Step::Implemented, spent, worked).unwrap();
    }
    record
}

/// The same record once the run is to go `back`, and nothing of that is done.
pub(super) fn to_go_back(mut record: Record, back: GoBack) -> Record {
    let run = &record.progress.run;
    let Some(FilesOf::Can(there)) = run.files_of(back.to) else {
        panic!("{:?}", run.files_of(back.to));
    };
    let going = GoingBack {
        request: BackRequest::try_from(said("w-back", "Try it by hand.", Some(back))).unwrap(),
        from: CommitSha::parse(&"f".repeat(40)).unwrap(),
        put_back: back.files.then(|| PutBack {
            to: there,
            message: "Bring the files back".to_owned(),
        }),
    };
    let goes = Step::GoesBack(Box::new(going));
    record.progress.run = run.after(goes, Spent::default()).unwrap();
    record
}

/// The same record once the run went back, which did that to its `files`.
pub(super) fn went_back(mut record: Record, files: FilesWentBack) -> Record {
    let at = OffsetDateTime::UNIX_EPOCH;
    let went = Step::WentBack { at };
    record.progress.run = record.progress.run.after(went, Spent::default()).unwrap();
    record.progress.landed = Some(Landed {
        files,
        commit: CommitSha::parse(&"f".repeat(40)).unwrap(),
    });
    record
}

pub(super) fn place() -> Workplace {
    Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
        from: None,
    }
}

fn new_run() -> Run {
    let limits = Limits::new(time::Duration::HOUR, 3, None).unwrap();
    Run::new(RunKey::parse("r-0123456789ab").unwrap(), ItemId(1), limits)
}

fn record_of(new: Run, place: Workplace, checkout: &str, steps: Vec<Step>, safe: bool) -> Record {
    let run = iter::once(Step::Prepared(place))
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

/// The same record of a run that had two sessions and works in the one numbered `current`, which takes
/// `used` of 200 tokens.
pub(super) fn in_session(mut record: Record, current: u32, used: u64) -> Record {
    let session = |number: u32| {
        let mut session = json!({
            "number": number, "program": "Some Agent", "began_at": "2026-01-02T03:04:05Z",
        });
        if number == current {
            session["context"] = json!({"used": used, "window": 200});
        }
        session
    };
    let sessions = json!({"current": current, "list": [session(1), session(2)]});
    record.progress.sessions = serde_json::from_value(sessions).unwrap();
    record
}

/// The end of the checks, each with one of `results`.
pub(super) fn checked(results: &[bool]) -> Step {
    let check = |passed: &bool| Check {
        name: "tests".to_owned(),
        expect: Expect::Pass,
        passed: *passed,
        output: String::new(),
        whole: None,
        by: None,
    };
    Step::Checked(Checks::new(results.iter().map(check).collect()).unwrap())
}
