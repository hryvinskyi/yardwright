//! The contract of the pictures members add to what they say to their runs: kept with their run until
//! words name them, read with those words, and gone with them.

use super::runs::{key, over, save};
use super::*;

use yw_app::ports::Tx;
use yw_domain::item::{FileKind, FileName, SendingKey};
use yw_domain::retention::StepsPast;
use yw_domain::run::words::{
    KeptWords, RunWords, SaidToRun, WordPicture, WordPictures, WordsStand,
};
use yw_domain::run::{KeptRun, RunKey};

contract!(
    words_are_read_with_their_pictures_in_the_order_they_were_added,
    one_sending_of_a_picture_is_stored_once_for_each_run,
    a_picture_of_a_missing_run_fails_the_commit,
    words_name_only_pictures_their_run_has,
    pictures_the_run_heard_stay_when_more_is_said_and_go_apart_from_what_is_taken_back,
    a_picture_goes_over_to_the_words_said_in_place_of_others,
    a_picture_is_deleted_by_itself_only_until_words_name_it,
    pictures_of_words_take_the_room_of_files,
    pictures_no_words_name_are_deleted_oldest_first_and_no_more_than_asked,
    the_date_of_the_steps_spares_words_said_lately_with_their_pictures_and_a_picture_just_added,
);

/// A picture named by its key, said to hold so many bytes.
pub(super) fn picture(sending: &str, size: u64) -> WordPicture {
    WordPicture {
        key: sent(sending),
        name: FileName::parse(&format!("{sending}.png")).unwrap(),
        kind: FileKind::Png,
        size,
    }
}

/// Keeps a picture of a run, added at `added`, that holds its own key.
pub(super) async fn keep_picture(tx: &mut dyn Tx, run: &RunKey, picture: &WordPicture, added: i64) {
    let content = picture.key.as_str().as_bytes().to_vec();
    tx.insert_word_picture(A, run, picture, at(added), content)
        .await
        .unwrap();
}

fn sent(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

/// Words under `sending` that name `pictures`, said at `said`.
fn words(sending: &str, pictures: &[&WordPicture], said: i64) -> KeptWords {
    let pictures = pictures.iter().copied().cloned().collect();
    KeptWords {
        said: SaidToRun {
            key: sent(sending),
            text: RunWords::parse("Make it look like this.").unwrap(),
            pictures: WordPictures::new(pictures).unwrap(),
            wish: None,
        },
        said_at: at(said),
        stand: WordsStand::Waiting,
        too_old_came_at: None,
    }
}

/// The two runs `r-1` and `r-2` of Alice, kept.
async fn two_runs(store: &Arc<dyn Store>) -> [RunKey; 2] {
    seed(store).await;
    let runs = ["r-1", "r-2"].map(|name| over(name, &[FIRST], 10));
    for run in &runs {
        save(store, A, run).await;
    }
    runs.map(|run| run.run)
}

/// Which of the pictures `p-1` to `p-9` the run has, each with the words that name it.
async fn kept(tx: &mut dyn Tx, run: &RunKey) -> Vec<(String, Option<String>)> {
    let mut found = Vec::new();
    for number in 1..=9 {
        let name = format!("p-{number}");
        let picture = tx.word_picture(A, run, &sent(&name)).await.unwrap();
        found.extend(picture.map(|kept| (name, kept.words.map(|words| words.to_string()))));
    }
    found
}

fn unnamed(name: &str) -> (String, Option<String>) {
    (name.to_owned(), None)
}

fn named(name: &str, words: &str) -> (String, Option<String>) {
    (name.to_owned(), Some(words.to_owned()))
}

async fn words_are_read_with_their_pictures_in_the_order_they_were_added(store: Arc<dyn Store>) {
    let [first, second] = two_runs(&store).await;
    let [last, before] = [picture("p-2", 9), picture("p-1", 8)];
    let mut tx = store.begin().await.unwrap();
    for (run, picture) in [(&first, &before), (&first, &last), (&second, &before)] {
        keep_picture(tx.as_mut(), run, picture, 11).await;
    }
    let said = words("w-1", &[&last, &before], 12);
    tx.save_run_words(A, &first, &said).await.unwrap();
    let bare = words("w-1", &[], 12);
    tx.save_run_words(A, &second, &bare).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.run_words(A, &first).await.unwrap(), Some(said));
    assert_eq!(tx.run_words(A, &second).await.unwrap(), Some(bare));
    let kept = tx.word_picture(A, &first, &last.key).await.unwrap();
    let kept = kept.map(|kept| (kept.picture, kept.words));
    assert_eq!(kept, Some((last.clone(), Some(sent("w-1")))));
    for (project, run, picture, held) in [
        (A, &first, &last, true),
        (A, &second, &before, true),
        (A, &second, &last, false),
        (B, &first, &last, false),
    ] {
        let read = tx.word_picture(project, run, &picture.key).await.unwrap();
        assert_eq!(read.is_some(), held, "{project:?} {run} {picture:?}");
        let content = tx.word_picture_content(project, run, &picture.key).await;
        let expected = held.then(|| picture.key.as_str().as_bytes().to_vec());
        assert_eq!(content.unwrap(), expected, "{project:?} {run} {picture:?}");
    }
    for (project, run, count) in [(A, &first, 2), (A, &second, 1), (B, &first, 0)] {
        let counted = tx.count_word_pictures(project, run).await.unwrap();
        assert_eq!(counted, count, "{project:?} {run}");
    }
}

async fn one_sending_of_a_picture_is_stored_once_for_each_run(store: Arc<dyn Store>) {
    let [first, second] = two_runs(&store).await;
    let mut tx = store.begin().await.unwrap();
    keep_picture(tx.as_mut(), &first, &picture("p-1", 3), 11).await;
    let another = picture("p-1", 4);
    let again = tx.insert_word_picture(A, &first, &another, at(12), b"else".to_vec());
    assert!(is_duplicate(again.await));
    keep_picture(tx.as_mut(), &second, &another, 12).await;
    let read = tx.word_picture(A, &first, &sent("p-1")).await.unwrap();
    assert_eq!(read.unwrap().picture, picture("p-1", 3));
}

async fn a_picture_of_a_missing_run_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    keep_picture(tx.as_mut(), &key("r-1"), &picture("p-1", 3), 11).await;
    assert!(tx.commit().await.is_err());
}

async fn words_name_only_pictures_their_run_has(store: Arc<dyn Store>) {
    let [first, second] = two_runs(&store).await;
    let others = picture("p-1", 3);
    let mut tx = store.begin().await.unwrap();
    keep_picture(tx.as_mut(), &second, &others, 11).await;
    let refused = tx
        .save_run_words(A, &first, &words("w-1", &[&others], 12))
        .await;
    assert!(
        matches!(refused, Err(StoreError::Corrupt { .. })),
        "{refused:?}"
    );
}

async fn pictures_the_run_heard_stay_when_more_is_said_and_go_apart_from_what_is_taken_back(
    store: Arc<dyn Store>,
) {
    let [run, _] = two_runs(&store).await;
    let pictures = ["p-1", "p-2", "p-3"].map(|name| picture(name, 3));
    let mut tx = store.begin().await.unwrap();
    for picture in &pictures {
        keep_picture(tx.as_mut(), &run, picture, 11).await;
    }
    let heard = KeptWords {
        stand: WordsStand::Heard(at(13)),
        ..words("w-1", &[&pictures[0]], 12)
    };
    tx.save_run_words(A, &run, &heard).await.unwrap();
    let more = words("w-2", &[&pictures[1]], 14);
    tx.save_run_words(A, &run, &more).await.unwrap();
    assert_eq!(tx.run_words(A, &run).await.unwrap(), Some(more));
    let [first, third] = [named("p-1", "w-1"), unnamed("p-3")];
    assert_eq!(
        kept(tx.as_mut(), &run).await,
        [first.clone(), named("p-2", "w-2"), third.clone()]
    );
    tx.delete_run_words(A, &run).await.unwrap();
    assert_eq!(kept(tx.as_mut(), &run).await, [first, third]);
}

async fn a_picture_goes_over_to_the_words_said_in_place_of_others(store: Arc<dyn Store>) {
    let [run, other] = two_runs(&store).await;
    let [stays, goes] = ["p-1", "p-2"].map(|name| picture(name, 3));
    let mut tx = store.begin().await.unwrap();
    for run in [&run, &other] {
        for picture in [&stays, &goes] {
            keep_picture(tx.as_mut(), run, picture, 11).await;
        }
        let said = words("w-1", &[&goes, &stays], 12);
        tx.save_run_words(A, run, &said).await.unwrap();
    }
    let instead = words("w-2", &[&stays], 13);
    tx.save_run_words(A, &run, &instead).await.unwrap();
    tx.delete_pictures_of_words(A, &run, &sent("w-1"))
        .await
        .unwrap();
    assert_eq!(kept(tx.as_mut(), &run).await, [named("p-1", "w-2")]);
    assert_eq!(tx.run_words(A, &run).await.unwrap(), Some(instead));
    assert_eq!(tx.count_word_pictures(A, &other).await.unwrap(), 2);
}

async fn a_picture_is_deleted_by_itself_only_until_words_name_it(store: Arc<dyn Store>) {
    let [run, other] = two_runs(&store).await;
    let pictures = ["p-1", "p-2"].map(|name| picture(name, 3));
    let mut tx = store.begin().await.unwrap();
    for picture in &pictures {
        keep_picture(tx.as_mut(), &run, picture, 11).await;
    }
    let said = words("w-1", &[&pictures[0]], 12);
    tx.save_run_words(A, &run, &said).await.unwrap();
    for (project, run, name, is_deleted) in [
        (A, &run, "p-1", false),
        (B, &run, "p-2", false),
        (A, &other, "p-2", false),
        (A, &run, "p-2", true),
        (A, &run, "p-2", false),
    ] {
        let deleted = tx.delete_word_picture(project, run, &sent(name)).await;
        assert_eq!(deleted.unwrap(), is_deleted, "{project:?} {run} {name}");
    }
    assert_eq!(kept(tx.as_mut(), &run).await, [named("p-1", "w-1")]);
}

async fn pictures_of_words_take_the_room_of_files(store: Arc<dyn Store>) {
    let [first, second] = two_runs(&store).await;
    let mut tx = store.begin().await.unwrap();
    keep_picture(tx.as_mut(), &first, &picture("p-1", 700), 11).await;
    keep_picture(tx.as_mut(), &second, &picture("p-1", 30), 11).await;
    assert_eq!(tx.files_size(A).await.unwrap(), 730);
    assert_eq!(tx.files_size(B).await.unwrap(), 0);
}

async fn pictures_no_words_name_are_deleted_oldest_first_and_no_more_than_asked(
    store: Arc<dyn Store>,
) {
    let [first, second] = two_runs(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (run, name, added) in [
        (&first, "p-1", 42),
        (&second, "p-2", 41),
        (&first, "p-3", 43),
        (&first, "p-4", 50),
        (&first, "p-5", 40),
    ] {
        keep_picture(tx.as_mut(), run, &picture(name, 3), added).await;
    }
    let said = words("w-1", &[&picture("p-5", 3)], 44);
    tx.save_run_words(A, &first, &said).await.unwrap();
    assert_eq!(tx.delete_old_word_pictures(B, at(50), 9).await.unwrap(), 0);
    assert_eq!(tx.delete_old_word_pictures(A, at(50), 2).await.unwrap(), 2);
    let [late, of_words] = [unnamed("p-4"), named("p-5", "w-1")];
    assert_eq!(
        kept(tx.as_mut(), &first).await,
        [unnamed("p-3"), late.clone(), of_words.clone()]
    );
    assert_eq!(kept(tx.as_mut(), &second).await, []);
    assert_eq!(tx.delete_old_word_pictures(A, at(50), 2).await.unwrap(), 1);
    assert_eq!(kept(tx.as_mut(), &first).await, [late, of_words]);
}

async fn the_date_of_the_steps_spares_words_said_lately_with_their_pictures_and_a_picture_just_added(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let ended = over("r-ended", &[FIRST], 10);
    let silent = KeptRun {
        ended_at: None,
        ..over("r-silent", &[FIRST], 10)
    };
    for run in [&ended, &silent] {
        save(&store, A, run).await;
    }
    let pictures = ["p-1", "p-2", "p-3", "p-4"].map(|name| picture(name, 3));
    let mut tx = store.begin().await.unwrap();
    // The run is over, so nobody is about to say anything to it.
    keep_picture(tx.as_mut(), &ended.run, &pictures[0], 20).await;
    for (picture, added) in pictures.iter().zip([11, 11, 19, 20]) {
        keep_picture(tx.as_mut(), &silent.run, picture, added).await;
    }
    for said in [
        words("w-1", &[&pictures[0]], 12),
        words("w-2", &[&pictures[1]], 20),
    ] {
        tx.save_run_words(A, &silent.run, &said).await.unwrap();
    }
    let past = StepsPast {
        ended: at(20),
        silent: at(20),
    };
    let mut gone = Vec::new();
    for _ in 0..3 {
        gone.push(tx.delete_old_run_steps(A, &past, 1).await.unwrap());
    }
    assert_eq!(gone, [1, 1, 0], "what stays brings no run up again");
    assert_eq!(kept(tx.as_mut(), &ended.run).await, []);
    assert_eq!(
        kept(tx.as_mut(), &silent.run).await,
        [named("p-2", "w-2"), unnamed("p-4")]
    );
    assert_eq!(
        tx.run_words(A, &silent.run).await.unwrap(),
        Some(words("w-2", &[&pictures[1]], 20))
    );
}
