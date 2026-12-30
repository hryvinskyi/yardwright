//! What a run says and does about a pull request that was open before it and that it published nothing
//! in, beside one that holds its own work.

use time::Duration;
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{RunKey, Spent};

use super::super::journal::record::tests::{attempt, found};
use super::super::journal::record::{Beginning, CiOutcome, KeptWork, Record};
use super::super::sample::{
    asked_for_in_a_pull, begun_in_a_pull, published, record, with_settings,
};
use super::drive::ready;
use super::open_pull::within_its_limits;
use super::resume::Aim;
use super::{ci, handoff, publication, reviewed, taken_up};

const SETTINGS: &str = "[run.labels]\npr = 'made-by-a-run'\n[run.ci]\ncomment = '/ship {commit}'\n";

/// Both runs with their pull request at the same commit, told of on every claim: the one that published
/// its work there, with the text of an earlier commit still in it, and the one that began in it.
fn both() -> [Record; 2] {
    let mut own = published(CiOutcome::Accepted, true);
    own.ci = None;
    [own, begun_in_a_pull()].map(|mut record| {
        record.acknowledged.insert(record.item());
        with_settings(record, SETTINGS)
    })
}

/// The same with their pull request behind work that goes on.
fn at_work(mut record: Record) -> Record {
    record.standing = record.publication.take();
    record
}

#[test]
fn a_pull_request_that_the_run_only_began_in_takes_its_work_and_gets_nothing_else_from_it() {
    type Reader = fn(&Record) -> bool;
    let readers: [(&str, Reader, [bool; 2]); 9] = [
        (
            "it is worked on again and its merge is looked for",
            |record| record.in_a_pull().is_some(),
            [true, true],
        ),
        (
            "its claims know the pull request",
            handoff::handoffs_complete,
            [true, true],
        ),
        (
            "the claim beside its item is to know it",
            |record| {
                let mut record = record.clone();
                let items = &mut record.publication.as_mut().unwrap().target.items;
                items.extend(record.related.iter().map(|link| link.item));
                !handoff::handoffs_complete(&record)
            },
            [true, false],
        ),
        (
            "new work replaces its commit",
            |record| {
                let shown = record.publication.as_ref().unwrap().target.head.clone();
                let record = at_work(record.clone());
                publication::replaced(&record) == Some(shown.clone())
                    && publication::updated(&record).is_some_and(|(before, _)| before.head == shown)
            },
            [true, true],
        ),
        ("its label is due", handoff::label_pending, [true, false]),
        (
            "its text is due",
            |record| handoff::due_text(record).is_some(),
            [true, false],
        ),
        ("its checks are followed", ci::due, [true, false]),
        (
            "it holds work of the run",
            Record::is_published,
            [true, false],
        ),
        (
            "it gets time beside that of the work",
            |record| {
                let mut record = record.clone();
                let nearly_all = Duration::HOUR - Duration::seconds(30);
                record
                    .progress
                    .run
                    .record_stage_spent(Spent::time(nearly_all));
                let (began, deadline) = ready::time_for(&record).unwrap();
                deadline - began > std::time::Duration::from_secs(30)
            },
            [true, false],
        ),
    ];
    let [own, begun] = both();
    for (what, reader, expected) in readers {
        assert_eq!([reader(&own), reader(&begun)], expected, "{what}");
    }
}

#[test]
fn of_the_merge_of_a_pull_request_that_it_only_began_in_a_run_says_that_it_published_nothing_there()
{
    let pull = PrRef::parse("acme/widgets#7").unwrap();
    let merged = CommitSha::parse(&"b".repeat(40)).unwrap();
    let [own, begun] = both().map(|record| {
        let attempt = record.publication.unwrap();
        reviewed::evidence_of(&attempt, None, &pull, &merged)
    });
    assert!(own.contains("checked commit"), "{own}");
    assert_eq!(
        begun,
        "Pull request acme/widgets#7 merged. Run r-0123456789ab began in it and published nothing \
         there, so it vouches for none of this work."
    );
}

/// Its person has it go on with no word: what there is to do is the item.
#[test]
fn a_run_that_owes_its_item_is_gone_on_with_and_what_it_leaves_is_published() {
    let kept = |owed| KeptWork {
        head: CommitSha::parse(&"c".repeat(40)).unwrap(),
        on: CommitSha::parse(&"b".repeat(40)).unwrap(),
        owed,
        goes_along: false,
    };
    let begun = begun_in_a_pull();
    assert!(taken_up::has_more(&begun, &Aim::GoOn));
    assert!(taken_up::is_owed(&begun.progress.run, Some(&kept(false))));
    let own = published(CiOutcome::Accepted, false);
    assert!(!taken_up::has_more(&own, &Aim::GoOn));
    assert!(!taken_up::is_owed(&own.progress.run, Some(&kept(true))));
}

/// Its person can still take the work out by hand, or have a run of another item begin there: its own is in
/// review with the pull request, and one that works with the code of a fork is agreed to anew. No run begins
/// from a branch that is in a fork.
#[test]
fn a_run_that_spent_its_time_names_its_branch_and_how_another_run_begins_from_its_pull_request() {
    let spent = |beginning| {
        let mut record = published(CiOutcome::Accepted, false);
        record.beginning = beginning;
        let limit = record.progress.run.limits().time();
        record.progress.run.record_stage_spent(Spent::time(limit));
        record
    };
    let there = |from_fork, fork_run: Option<&str>| {
        let Beginning::Pull(mut then) = asked_for_in_a_pull() else {
            panic!("it begins from a pull request");
        };
        then.from_fork = from_fork;
        then.fork_run = fork_run.map(|run| RunKey::parse(run).unwrap());
        Some(Beginning::Pull(then))
    };
    let from = Some("yw run <ITEM> --from r-0123456789ab.");
    let with_its_code = Some("yw run <ITEM> --from r-0123456789ab --run-fork-code.");
    let commit = CommitSha::parse(&"c".repeat(40)).unwrap();
    let base = "release/2".parse().unwrap();
    let of_a_fork = || there(false, Some("r-00000000000a"));
    for (what, beginning, aim, begins) in [
        ("goes on", None, Aim::GoOn, from),
        ("gets its base", None, Aim::BringInBase, from),
        ("another base", None, Aim::Retarget { base }, from),
        ("from others", None, Aim::GoOnFrom { commit }, from),
        ("publishes", None, Aim::Publish, None),
        ("code of a fork", of_a_fork(), Aim::GoOn, with_its_code),
        ("in a fork", there(true, None), Aim::GoOn, None),
    ] {
        let refused = within_its_limits(&spent(beginning), &aim).unwrap_err();
        assert_eq!(refused.code, "run_limit_spent", "{what}");
        let said = refused.message;
        assert!(said.contains("alice/1-work"), "{what}: {said}");
        match begins {
            Some(command) => assert!(said.contains(command), "{what}: {said}"),
            None => assert!(!said.contains("--from"), "{what}: {said}"),
        }
    }
}

/// The run published there before its person had it go on from a commit of others.
#[test]
fn a_run_that_goes_on_from_a_commit_of_others_vouches_for_what_it_published_and_tells_of_it() {
    let mut record = published(CiOutcome::Accepted, false);
    let of_others = CommitSha::parse(&"c".repeat(40)).unwrap();
    let story = attempt("Bills were a cent off.", found()).target.story;
    record.publication.as_mut().unwrap().target.story = story;
    record.goes_on_from(of_others.clone());
    let begun = record.publication.as_ref().unwrap();
    assert_eq!(
        (begun.published_in(), &begun.target.head),
        (None, &of_others)
    );
    assert!(handoff::due_text(&record).is_none(), "nothing to say of it");
    assert!(record.published_story().is_some());

    let pull = PrRef::parse("acme/widgets#7").unwrap();
    let begun = record.publication.as_ref().unwrap();
    let said = reviewed::evidence_of(begun, record.text_of.last(), &pull, &of_others);
    assert!(
        said.contains(&format!("checked commit {}", "b".repeat(40))),
        "{said}"
    );
    assert!(
        said.contains(&format!("up to {of_others}, were not checked")),
        "{said}"
    );
}

/// The commit there has a story only where another run told one, which is not this run's to tell.
#[test]
fn a_run_tells_no_story_of_a_pull_request_that_it_only_began_in() {
    use yw_run::PublicationPhase::BeganIn;

    let pull = PrRef::parse("acme/widgets#7").unwrap();
    for (phase, is_told) in [(found(), true), (BeganIn { pull }, false)] {
        let mut record = record(vec![], true);
        record.standing = Some(attempt("Bills were a cent off.", phase));
        assert_eq!(record.published_story().is_some(), is_told);
    }
}
