//! What a run says and does about a pull request that was open before it and that it published nothing
//! in, beside one that holds its own work.

use time::Duration;
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::Spent;

use super::super::journal::record::{CiOutcome, KeptWork, Record};
use super::super::sample::{begun_in_a_pull, published, record, with_settings};
use super::drive::ready;
use super::resume::Aim;
use super::{ci, handoff, publication, reviewed, taken_up};

const SETTINGS: &str = "[run.labels]\npr = 'made-by-a-run'\n[run.ci]\ncomment = '/ship {commit}'\n";

/// Both runs with their pull request at the same commit, told of on every claim, and a text of an
/// earlier commit in it: the one that published its work there, and the one that began in it.
fn both() -> [Record; 2] {
    let mut own = published(CiOutcome::Accepted, true);
    own.ci = None;
    let mut begun = begun_in_a_pull();
    begun.text_of.clone_from(&own.text_of);
    [own, begun].map(|mut record| {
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
    let readers: [(&str, Reader, [bool; 2]); 8] = [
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
        reviewed::evidence_of(&attempt, &pull, &merged)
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
    assert!(taken_up::has_more(&begun, Aim::GoOn));
    assert!(taken_up::is_owed(&begun.progress.run, Some(&kept(false))));
    let own = published(CiOutcome::Accepted, false);
    assert!(!taken_up::has_more(&own, Aim::GoOn));
    assert!(!taken_up::is_owed(&own.progress.run, Some(&kept(true))));
}

/// The commit there has a story only where another run told one, which is not this run's to tell.
#[test]
fn a_run_tells_no_story_of_a_pull_request_that_it_only_began_in() {
    use super::super::journal::record::tests::{attempt, found};
    use yw_run::PublicationPhase::BeganIn;

    let pull = PrRef::parse("acme/widgets#7").unwrap();
    for (phase, is_told) in [(found(), true), (BeganIn { pull }, false)] {
        let mut record = record(vec![], true);
        record.standing = Some(attempt("Bills were a cent off.", phase));
        assert_eq!(record.published_story().is_some(), is_told);
    }
}
