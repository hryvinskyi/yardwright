//! A run that its person has go back to an earlier turn of its agent, with real git.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};

use yw_domain::run::turns::{GoBack, GoBackTo, ReturnNumber, TurnNumber};
use yw_domain::run::wishes::WordsWish;
use yw_run::{Bringing, Does};
use yw_run_local::in_the_way;

use super::round_answers::{answers, says};
use super::round_merges::base_gets;
use super::round_sessions::{anew, sessions, taken_up_with};
use super::round_steps::{pipeline, required, work};
use super::*;
use crate::copied_files::paths;

/// An agent whose first two calls change the same files, and whose others each add one of their own.
pub(super) const WORKS: &str =
    "1) echo 'one skip_zero' > refund.rs; echo one > first.rs; echo 'Did one.' ;;
     2) echo 'two skip_zero' > refund.rs; rm first.rs; echo two > second.rs; echo 'Did two.' ;;
     *) echo $n > call-$n.rs; echo \"Did $n.\" ;;";

/// A run whose agent does [`WORKS`].
pub(super) fn factory() -> Factory {
    doing(WORKS)
}

/// A run whose agent does these `works` and counts what its sessions cost.
pub(super) fn doing(works: &str) -> Factory {
    let mut factory = Factory::new(works, APPROVE, 0);
    factory.implementer.sessions = Some(Mutex::default());
    factory
}

/// `text` said under the key `key`, with what is asked for beside it.
fn said(key: &str, text: &str, wish: Option<WordsWish>) -> SaidToRun {
    SaidToRun {
        key: SendingKey::parse(key).unwrap(),
        wish,
        ..words(text)
    }
}

pub(super) fn more() -> SaidToRun {
    said("w-more", "Do more.", None)
}

/// The words that have the run go back to where it was when this turn had ended.
pub(super) fn back_after(turn: u32, files: bool) -> SaidToRun {
    let to = GoBackTo::After(TurnNumber::new(turn).unwrap());
    let wish = WordsWish::to_go_back(GoBack { to, files });
    said("w-back", "Do it another way.", Some(wish))
}

/// The words that have it go back with the files to where it was before its first return.
fn back_before() -> SaidToRun {
    let to = GoBackTo::Before(ReturnNumber::new(1).unwrap());
    let wish = WordsWish::to_go_back(GoBack { to, files: true });
    said("w-again", "The first way was better.", Some(wish))
}

/// The run's work from where `progress` stands. Its person says each of `says` once the run holds that
/// many turns, and `each` sees every checkpoint after that.
pub(super) fn go_on_told(
    factory: &Factory,
    progress: Progress,
    says: &[(usize, SaidToRun)],
    mut each: impl FnMut(&Progress),
) -> Progress {
    let mut says: VecDeque<_> = says.iter().cloned().collect();
    factory.go_on(progress, |progress| {
        let turns = turns(progress);
        if says.front().is_some_and(|(after, _)| *after == turns) {
            let said = says.pop_front().map(|(_, said)| said);
            factory.desk.waits.replace(said);
        }
        each(progress);
    })
}

/// How many turns the run holds.
fn turns(progress: &Progress) -> usize {
    progress.run.turns().all().len()
}

fn returns(progress: &Progress) -> usize {
    progress.run.turns().returns().len()
}

/// Whether the agent of the run ended this many turns and nothing was done about them yet.
fn has_ended(progress: &Progress, many: usize) -> bool {
    turns(progress) == many && *progress.run.state() == State::Checking && returns(progress) == 0
}

/// The names of the files of work in the tree of the run.
fn files(factory: &Factory) -> Vec<String> {
    let listed = git(&factory.tree(), &["ls-files"]);
    let files = listed.lines().filter(|file| file.ends_with(".rs"));
    files.map(str::to_owned).collect()
}

/// How many commits the work of the run is.
fn commits(factory: &Factory) -> String {
    git(
        &factory.tree(),
        &["rev-list", "--count", "origin/main..HEAD"],
    )
}

/// What git calls the files of `commit` together.
fn all_of(factory: &Factory, commit: &str) -> String {
    let files = format!("{commit}^{{tree}}");
    git(&factory.tree(), &["rev-parse", &files])
}

#[test]
fn a_run_goes_back_to_a_turn_and_to_before_that_with_all_there_was_and_counts_no_cost_twice() {
    let factory = factory();
    let says = [(1, more()), (2, back_after(1, true)), (3, back_before())];
    let mut at_third = Vec::new();
    let progress = go_on_told(
        &factory,
        factory.prepared(Pipeline::feature()),
        &says,
        |progress| {
            if has_ended(progress, 2) {
                fs::write(factory.tree().join("notes.rs"), "of the person").unwrap();
            }
            if turns(progress) == 3 && at_third.is_empty() {
                at_third = files(&factory);
            }
        },
    );
    assert_eq!(*progress.run.state(), published());
    let of_base = ["call-3.rs", "first.rs", "refund.rs"];
    assert_eq!(at_third, of_base);
    let of_all = ["call-4.rs", "notes.rs", "refund.rs", "second.rs"];
    assert_eq!(files(&factory), of_all);
    assert_eq!(read(&factory.tree().join("notes.rs")), "of the person");

    let agent = &factory.implementer;
    let in_sessions: Vec<_> = (1..=4).map(|call| agent.session(call)).collect();
    assert_eq!(in_sessions, ["", "s-1", "", "s-1"]);
    assert_eq!(sessions(&progress), (1, 2));
    let calls = Money::from_micros(5000);
    assert_eq!(progress.run.spent().cost(), Some(calls), "one is a review");

    let told = agent.prompt(3);
    assert!(told.contains("Did one."), "{told}");
    assert!(told.contains("Do it another way."), "{told}");
    assert!(
        !told.contains("Do more.") && !told.contains("Did two."),
        "{told}"
    );
    let kept = fs::read_dir(factory.bench.dir.path().join("records")).unwrap();
    let kept = kept.filter(|kept| {
        let name = kept.as_ref().unwrap().file_name();
        name.to_string_lossy().contains("implementing")
    });
    assert_eq!(kept.count(), 4, "each call has its records");
}

#[test]
fn a_return_that_was_cut_off_anywhere_is_done_once_with_the_same_files() {
    let is_written: fn(&Progress) -> bool = |progress| progress.run.going_back().is_some();
    let is_done: fn(&Progress) -> bool = |progress| returns(progress) == 1;
    for (falls, comes, is_saved) in [
        ("before the return is written down", is_written, false),
        ("with the return written down", is_written, true),
        ("before what was done is written down", is_done, false),
        ("with that written down", is_done, true),
    ] {
        let factory = factory();
        let mut saved = String::new();
        let fell = catch_unwind(AssertUnwindSafe(|| {
            let says = [(1, more()), (2, back_after(1, true))];
            go_on_told(
                &factory,
                factory.prepared(Pipeline::feature()),
                &says,
                |progress| {
                    if has_ended(progress, 2) {
                        fs::write(factory.tree().join("notes.rs"), "of the person").unwrap();
                    }
                    let falls_now = comes(progress);
                    if is_saved || !falls_now {
                        saved = serde_json::to_string(progress).unwrap();
                    }
                    assert!(!falls_now, "the process fell {falls}");
                },
            )
        }));
        assert!(fell.is_err(), "{falls}");

        let progress = factory.go_on(serde_json::from_str(&saved).unwrap(), |_| {});
        assert_eq!(*progress.run.state(), published(), "{falls}");
        assert_eq!((turns(&progress), returns(&progress)), (3, 1), "{falls}");
        assert_eq!(factory.implementer.calls(), 3, "{falls}");
        let of_work = ["call-3.rs", "first.rs", "refund.rs"];
        assert_eq!(files(&factory), of_work, "{falls}");
        // Two turns, what the person left, the files of the first turn, and the third turn.
        assert_eq!(commits(&factory), "5", "{falls}");
        let (first, back) = (all_of(&factory, "HEAD~4"), all_of(&factory, "HEAD~1"));
        assert_eq!(first, back, "{falls}");
        let left = git(&factory.tree(), &["show", "HEAD~2:notes.rs"]);
        assert_eq!(left, "of the person", "{falls}");
    }
}

#[test]
fn what_git_does_not_hold_stays_and_the_tree_is_made_ready_again() {
    let mut factory = factory();
    let checkout = factory.bench.checkout.clone();
    fs::write(checkout.join(".git/info/exclude"), "*.log\nlocal.toml\n").unwrap();
    fs::write(checkout.join("local.toml"), "key = 1\n").unwrap();
    factory.settings.copy = paths(&["local.toml"]);
    let trees = factory.bench.trees.clone();
    factory.bench.trees = trees.with_copied(factory.settings.copy.clone());
    factory.settings.prepare = vec![CheckCommand {
        name: "dependencies".to_owned(),
        command: "echo ready >> made.log".to_owned(),
        on: None,
    }];
    let says = [(1, more()), (2, back_after(1, true))];
    let progress = go_on_told(
        &factory,
        factory.prepared(Pipeline::feature()),
        &says,
        |progress| {
            if has_ended(progress, 2) {
                fs::write(factory.tree().join("made.log"), "before\n").unwrap();
            }
        },
    );
    assert_eq!(*progress.run.state(), published());
    let tree = factory.tree();
    assert_eq!(read(&tree.join("made.log")), "before\nready\n");
    assert_eq!(read(&tree.join("local.toml")), "key = 1\n");
}

#[test]
fn the_last_turn_of_an_earlier_session_is_gone_on_from_in_that_session_with_the_files_as_they_are()
{
    let factory = factory();
    let more = SaidToRun {
        key: more().key,
        ..anew("Do more.")
    };
    let says = [(1, more), (2, back_after(1, false))];
    let progress = go_on_told(
        &factory,
        factory.prepared(Pipeline::feature()),
        &says,
        |_| {},
    );
    assert_eq!(*progress.run.state(), published());
    let agent = &factory.implementer;
    let in_sessions: Vec<_> = (1..=3).map(|call| agent.session(call)).collect();
    assert_eq!(in_sessions, ["", "", "s-1"]);
    assert_eq!(sessions(&progress), (1, 2));
    let calls = Money::from_micros(4000);
    assert_eq!(progress.run.spent().cost(), Some(calls), "one is a review");
    assert_eq!(files(&factory), ["call-3.rs", "refund.rs", "second.rs"]);
    assert_eq!(commits(&factory), "3", "nothing was brought back");
}

/// Leaves in the tree of the run what a git leaves there that was killed: it keeps every other one from
/// the index.
fn lock(factory: &Factory) {
    let tree = factory.tree();
    let lock = git(&tree, &["rev-parse", "--git-path", "index.lock"]);
    fs::write(tree.join(lock), "").unwrap();
}

/// What a machine finds in the way, by what it does to a run that did its first turn, and what its tree
/// gets once the second one is done.
struct InTheWay {
    before: fn(&Factory, &mut Progress),
    after: fn(&Factory),
    brings: Option<Bringing>,
}

#[test]
fn words_that_ask_for_a_return_which_cannot_be_made_wait_with_the_reason_and_nothing_changes() {
    let nothing: fn(&Factory, &mut Progress) = |_, _| {};
    for (why, files) in [
        (WhyPutOff::FileInTheWay, true),
        (WhyPutOff::CommitGone, true),
        (WhyPutOff::OthersCameIn, true),
        (WhyPutOff::TooManySessions, true),
        (WhyPutOff::TreeLocked, true),
        (WhyPutOff::TreeLocked, false),
    ] {
        let factory = factory();
        let mut progress = factory.work();
        assert_eq!(*progress.run.state(), published(), "{why:?}");
        let row = match why {
            WhyPutOff::FileInTheWay => InTheWay {
                before: nothing,
                after: |factory| {
                    let ignored = factory.bench.checkout.join(".git/info/exclude");
                    fs::write(ignored, "first.rs\n").unwrap();
                    fs::write(factory.tree().join("first.rs"), "mine").unwrap();
                },
                brings: None,
            },
            WhyPutOff::CommitGone => InTheWay {
                before: |_, progress| {
                    let mut told = serde_json::to_value(&*progress).unwrap();
                    told["run"]["turns"]["all"][0]["to"] = "f".repeat(40).into();
                    *progress = serde_json::from_value(told).unwrap();
                },
                after: |_| {},
                brings: None,
            },
            WhyPutOff::OthersCameIn => InTheWay {
                before: nothing,
                after: |_| {},
                brings: Some(Bringing::of_base(base_gets(
                    &factory,
                    "other.rs",
                    "fn other() {}\n",
                ))),
            },
            WhyPutOff::TooManySessions => InTheWay {
                before: |_, progress| {
                    let sessions = progress.sessions.take().unwrap();
                    let first = sessions.all().first().unwrap();
                    let all = (1..=SessionNumber::MAX).map(|number| {
                        let mut session = first.clone();
                        session.number = SessionNumber::new(number).unwrap();
                        session
                    });
                    let all = RunSessions::new(SessionNumber::FIRST, all.collect());
                    progress.sessions = Some(all.unwrap());
                },
                after: |_| {},
                brings: None,
            },
            WhyPutOff::TreeLocked => InTheWay {
                before: nothing,
                after: lock,
                brings: None,
            },
            WhyPutOff::NoAgents
            | WhyPutOff::NotReady
            | WhyPutOff::BranchesApart
            | WhyPutOff::SubmoduleMoved
            | WhyPutOff::Other => unreachable!("{why:?} is not in the table"),
        };
        (row.before)(&factory, &mut progress);
        let taken_up = taken_up_with(progress, more(), row.brings);
        let says = [(2, back_after(1, files))];
        let mut is_done = false;
        let progress = go_on_told(&factory, taken_up, &says, |progress| {
            if has_ended(progress, 2) && !is_done {
                (row.after)(&factory);
                is_done = true;
            }
        });
        assert!(is_done, "{why:?}");
        assert_eq!(*progress.run.state(), published(), "{why:?}");
        assert_eq!((turns(&progress), returns(&progress)), (2, 0), "{why:?}");
        let put_off = progress.sessions.as_ref().unwrap().put_off().unwrap();
        assert_eq!((put_off.why, put_off.key.as_str()), (why, "w-back"));
        assert!(factory.desk.waits.borrow().is_some(), "{why:?}");
        let second = read(&factory.tree().join("second.rs"));
        assert_eq!(second, "two\n", "{why:?}");
        let first = fs::read_to_string(factory.tree().join("first.rs")).ok();
        let mine = (why == WhyPutOff::FileInTheWay).then(|| "mine".to_owned());
        assert_eq!(first, mine, "{why:?}");
    }
}

#[test]
fn a_file_that_comes_in_the_way_of_a_return_that_began_holds_the_run_up_until_it_is_gone() {
    let factory = factory();
    let mine = factory.tree().join("first.rs");
    let says = [(1, more()), (2, back_after(1, true))];
    let held_up = go_on_told(
        &factory,
        factory.prepared(Pipeline::feature()),
        &says,
        |progress| {
            if progress.run.going_back().is_some() && progress.run.held_up().is_none() {
                fs::write(&mine, "mine").unwrap();
            }
        },
    );
    // The server hears it too, and is told the name of no file.
    let why = "something stands in the way of the files that would come back";
    assert_eq!(held_up.run.held_up(), Some(why));
    let named = in_the_way(&factory.bench.trees, &held_up.run).unwrap();
    assert!(
        named.to_string().ends_with("come back: first.rs"),
        "{named}"
    );
    assert_eq!(read(&mine), "mine");
    assert_eq!(factory.implementer.calls(), 2);

    fs::remove_file(&mine).unwrap();
    let mut progress = held_up;
    progress.run.go_on();
    let progress = factory.go_on(progress, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(read(&mine), "one\n");
    assert_eq!(returns(&progress), 1);
}

#[test]
fn a_run_that_is_stopped_on_its_way_back_ends_with_all_the_files_back() {
    let mut factory = factory();
    factory.stop_at = Some(State::Preparing);
    let says = [(1, more()), (2, back_after(1, true))];
    let progress = go_on_told(
        &factory,
        factory.prepared(Pipeline::feature()),
        &says,
        |_| {},
    );
    assert_eq!(*progress.run.state(), State::Stopped);
    assert_eq!(returns(&progress), 1);
    assert_eq!(files(&factory), ["first.rs", "refund.rs"]);
    assert_eq!(git(&factory.tree(), &["status", "--porcelain"]), "");
    assert_eq!(factory.implementer.calls(), 2);
}

#[test]
fn words_that_ask_to_go_back_wait_until_the_tree_is_ready_to_be_left() {
    let factory = factory();
    let progress = factory.work();
    factory.desk.waits.replace(Some(back_after(1, true)));
    let progress = factory.go_on(taken_up_with(progress, more(), None), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!((turns(&progress), returns(&progress)), (2, 1));
    let told = factory.implementer.prompt(2);
    assert!(told.contains("Do it another way."), "{told}");
    assert!(!told.contains("Do more."), "{told}");
}

#[test]
fn an_agent_that_answers_does_not_hear_the_words_that_leave_its_answer_behind() {
    let answer = says("In words.");
    let works = "echo skip_zero > refund.rs; echo 'Done.'";
    let script = format!("[1-4]) {answer} ;;\n*) {works} ;;");
    let factory = doing(&script);
    let steps = pipeline(vec![
        ("plan", answers("Plan it.")),
        ("design", answers("Design it.")),
        ("work", work("Do it.")),
        ("checks", required()),
        ("review", Does::Review),
    ]);
    let mut is_said = false;
    let progress = factory.go_on(factory.prepared(&steps), |progress| {
        // The second agent is at work then.
        if turns(progress) == 1 && progress.run.agent_head().is_some() && !is_said {
            factory.desk.waits.replace(Some(back_after(1, false)));
            is_said = true;
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!((turns(&progress), returns(&progress)), (5, 1));
    // The run stands in the step of the turn it went back to.
    let told = factory.implementer.prompt(3);
    assert!(told.contains("Do it another way."), "{told}");
}

#[test]
fn words_that_ask_to_go_back_are_not_let_go_of_when_the_work_in_the_tree_cannot_be_saved() {
    let factory = factory();
    let says = [(1, back_after(1, false))];
    // Git says that it is there, and cannot take it into a commit.
    let checkout = &factory.bench.checkout;
    git(checkout, &["config", "filter.acme-seal.clean", "false"]);
    git(checkout, &["config", "filter.acme-seal.required", "true"]);
    let sealed = checkout.join(".git/info/attributes");
    fs::write(sealed, "notes.rs filter=acme-seal\n").unwrap();
    let mut is_there = false;
    let progress = go_on_told(
        &factory,
        factory.prepared(Pipeline::feature()),
        &says,
        |progress| {
            if has_ended(progress, 1) && !is_there {
                is_there = true;
                fs::write(factory.tree().join("notes.rs"), "of the person").unwrap();
            }
        },
    );
    let State::Failed(Failure::WorkChanged(_)) = progress.run.state() else {
        panic!("{:?}", progress.run.state())
    };
    assert!(!progress.run.knows(&back_after(1, false).key));
    // The desk loses the first word it gets of what is written down, and it got none.
    assert!(factory.desk.waits.borrow().is_some() && !factory.desk.lost.get());
}

#[test]
fn what_an_agent_left_whose_process_fell_is_saved_before_the_run_goes_back_also_when_that_falls_too()
 {
    let factory = factory();
    let begins = taken_up_with(factory.work(), more(), None);
    let half = factory.tree().join("half.rs");
    let mut saved = String::new();
    // The process falls while the agent is at work, and then once that work is a commit.
    for is_said in [false, true] {
        let progress = if is_said {
            factory.desk.waits.replace(Some(back_after(1, true)));
            serde_json::from_str(&saved).unwrap()
        } else {
            begins.clone()
        };
        let fell = catch_unwind(AssertUnwindSafe(|| {
            factory.go_on(progress, |progress| {
                let is_at_work = progress.run.agent_head().is_some();
                let is_written = progress.run.going_back().is_some();
                if !is_written {
                    saved = serde_json::to_string(progress).unwrap();
                }
                if is_at_work && !is_said {
                    fs::write(&half, "half").unwrap();
                }
                assert!(!is_written && !(is_at_work && !is_said), "the process fell");
            })
        }));
        assert!(fell.is_err(), "{is_said}");
    }
    let progress = factory.go_on(serde_json::from_str(&saved).unwrap(), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(files(&factory), ["refund.rs", "second.rs"]);
    assert_eq!(git(&factory.tree(), &["show", "HEAD~2:half.rs"]), "half");
    let session = factory.implementer.session(2);
    assert_eq!(session, "", "an agent had begun in the one of that turn");
}
