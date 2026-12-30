//! The contract of the pictures the stories of runs name: kept with their run, counted with the files
//! of items, and gone with the steps or the story they belong to.

use super::*;

use yw_app::ports::{PictureStand, PictureStands, Tx};
use yw_domain::ids::FileId;
use yw_domain::item::{AttachedFile, FileKind, FileName, FilePlace, SendingKey};
use yw_domain::retention::StepsPast;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::view::{Picture, PictureDigest, PngSize};
use yw_domain::run::{
    KeptRun, KeptSteps, RunItem, RunItems, RunKey, RunReport, RunStanding, RunState,
};

contract!(
    a_picture_is_kept_and_replaced_under_its_digest_in_its_own_run_alone,
    a_picture_of_a_missing_run_fails_the_commit,
    pictures_take_the_room_of_files_as_long_as_their_bytes_are_kept,
    what_pictures_hold_goes_with_the_steps_a_few_runs_at_a_time_and_the_mark_stays,
    the_pictures_of_a_story_told_to_nobody_go_with_what_its_member_alone_may_read,
);

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

/// A run of `member` that ended at `ended`, with a story told to everybody or not.
fn run(name: &str, member: MemberId, ended: i64, shared: bool) -> KeptRun {
    KeptRun {
        run: key(name),
        member,
        report: RunReport {
            seq: 1,
            standing: RunStanding {
                state: RunState::Merged,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![RunItem {
                item: FIRST,
                claimed_at: None,
            }])
            .unwrap(),
            machine: None,
            spending: None,
            story: Some(PublishedStory {
                story: Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap(),
                pull: PrRef::parse("acme/widgets#7").unwrap(),
                shared,
            }),
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        },
        started_at: at(1),
        reported_at: at(ended),
        ended_at: Some(at(ended)),
        steps: KeptSteps::default(),
        changed: None,
        turned_seq: 0,
    }
}

fn digest(digit: char) -> PictureDigest {
    PictureDigest::parse(&digit.to_string().repeat(64)).unwrap()
}

/// The picture named by 64 times `digit`, of so many bytes.
fn picture(digit: char, bytes: u64) -> Picture {
    let size = PngSize {
        width: 8,
        height: 6,
    };
    let commit = CommitSha::parse("abc1234").unwrap();
    Picture::new(digest(digit), size, bytes, commit).unwrap()
}

/// Keeps a picture of a run with what it holds, or marks that there was no room for it.
async fn save(tx: &mut dyn Tx, run: &str, picture: &Picture, content: Option<&[u8]>) {
    let content = content.map(<[u8]>::to_vec);
    tx.save_run_picture(A, &key(run), picture, content, at(5))
        .await
        .unwrap();
}

/// How the pictures of these runs stand.
async fn stands(tx: &mut dyn Tx, runs: &[&str]) -> BTreeMap<RunKey, PictureStands> {
    let runs = runs.iter().map(|run| key(run)).collect();
    tx.run_pictures(A, &runs).await.unwrap()
}

fn of(run: &str, stands: &[(char, PictureStand)]) -> (RunKey, PictureStands) {
    let stands = stands.iter().map(|(digit, stand)| (digest(*digit), *stand));
    (key(run), stands.collect())
}

async fn a_picture_is_kept_and_replaced_under_its_digest_in_its_own_run_alone(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for name in ["r-1", "r-2", "r-3"] {
        let run = run(name, ALICE, 10, true);
        tx.save_reported_run(A, &run).await.unwrap();
    }
    save(tx.as_mut(), "r-1", &picture('a', 4), None).await;
    save(tx.as_mut(), "r-1", &picture('b', 2), None).await;
    save(tx.as_mut(), "r-1", &picture('c', 2), Some(b"cc")).await;
    save(tx.as_mut(), "r-2", &picture('b', 2), Some(b"bb")).await;
    save(tx.as_mut(), "r-1", &picture('a', 4), Some(&[0, 0xff, 1, 2])).await;
    tx.delete_run_pictures(A, &key("r-1"), &[digest('c')].into())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let first = of(
        "r-1",
        &[('a', PictureStand::Kept), ('b', PictureStand::NoRoom)],
    );
    let second = of("r-2", &[('b', PictureStand::Kept)]);
    assert_eq!(
        stands(tx.as_mut(), &["r-1", "r-2", "r-3"]).await,
        [first.clone(), second].into()
    );
    assert_eq!(stands(tx.as_mut(), &["r-1"]).await, [first].into());
    let elsewhere = [key("r-1")].into();
    assert!(tx.run_pictures(B, &elsewhere).await.unwrap().is_empty());
    for (project, run, digit, held) in [
        (A, "r-1", 'a', Some(vec![0, 0xff, 1, 2])),
        (A, "r-1", 'b', None),
        (A, "r-1", 'c', None),
        (A, "r-2", 'b', Some(b"bb".to_vec())),
        (B, "r-1", 'a', None),
    ] {
        let (run, sha256) = (key(run), digest(digit));
        let read = tx.run_picture_content(project, &run, &sha256);
        assert_eq!(read.await.unwrap(), held, "{run} {digit}");
    }
}

async fn a_picture_of_a_missing_run_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    save(tx.as_mut(), "r-1", &picture('a', 1), Some(b"a")).await;
    assert!(tx.commit().await.is_err());
}

async fn pictures_take_the_room_of_files_as_long_as_their_bytes_are_kept(store: Arc<dyn Store>) {
    seed(&store).await;
    let file = AttachedFile {
        id: FileId(91),
        item: FIRST,
        place: FilePlace::Item,
        name: FileName::parse("log.txt").unwrap(),
        kind: FileKind::Text,
        size: 5,
        by: ALICE,
        at: at(1),
    };
    let sent = SendingKey::parse("k-1").unwrap();
    let mut tx = store.begin().await.unwrap();
    tx.save_reported_run(A, &run("r-1", ALICE, 10, true))
        .await
        .unwrap();
    save(tx.as_mut(), "r-1", &picture('a', 20), Some(&[1; 20])).await;
    save(tx.as_mut(), "r-1", &picture('b', 300), None).await;
    assert_eq!(tx.files_size(A).await.unwrap(), 20, "without a file");
    tx.insert_file(A, &file, &sent, b"lines".to_vec())
        .await
        .unwrap();
    assert_eq!(tx.files_size(A).await.unwrap(), 25);
    assert_eq!(tx.files_size(B).await.unwrap(), 0);
    let past = StepsPast {
        ended: at(20),
        silent: at(20),
    };
    tx.delete_old_run_steps(A, &past, 9).await.unwrap();
    assert_eq!(tx.files_size(A).await.unwrap(), 5);
}

async fn what_pictures_hold_goes_with_the_steps_a_few_runs_at_a_time_and_the_mark_stays(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (name, ended) in [("r-1", 19), ("r-2", 19), ("r-3", 19), ("r-late", 20)] {
        let run = run(name, ALICE, ended, true);
        tx.save_reported_run(A, &run).await.unwrap();
        save(tx.as_mut(), name, &picture('a', 1), Some(b"a")).await;
        save(tx.as_mut(), name, &picture('b', 1), None).await;
    }
    let past = StepsPast {
        ended: at(20),
        silent: at(5),
    };
    let mut gone = Vec::new();
    for _ in 0..3 {
        gone.push(tx.delete_old_run_steps(A, &past, 2).await.unwrap());
    }
    assert_eq!(gone, [2, 1, 0]);
    let old = [('a', PictureStand::Old), ('b', PictureStand::NoRoom)];
    let late = [('a', PictureStand::Kept), ('b', PictureStand::NoRoom)];
    let expected = [
        of("r-1", &old),
        of("r-2", &old),
        of("r-3", &old),
        of("r-late", &late),
    ];
    let runs = ["r-1", "r-2", "r-3", "r-late"];
    assert_eq!(stands(tx.as_mut(), &runs).await, expected.into());
    let (run, sha256) = (key("r-1"), digest('a'));
    let content = tx.run_picture_content(A, &run, &sha256);
    assert_eq!(content.await.unwrap(), None);
}

async fn the_pictures_of_a_story_told_to_nobody_go_with_what_its_member_alone_may_read(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let runs = ["r-alices", "r-alices-told", "r-bobs"];
    for (name, (member, shared)) in runs
        .iter()
        .zip([(ALICE, false), (ALICE, true), (BOB, false)])
    {
        let run = run(name, member, 10, shared);
        tx.save_reported_run(A, &run).await.unwrap();
        save(tx.as_mut(), name, &picture('a', 1), Some(b"a")).await;
    }
    tx.delete_run_steps_of(A, ALICE).await.unwrap();
    let kept = [('a', PictureStand::Kept)];
    assert_eq!(
        stands(tx.as_mut(), &runs).await,
        [of("r-alices-told", &kept), of("r-bobs", &kept)].into()
    );
}
