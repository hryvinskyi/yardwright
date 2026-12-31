//! The pictures members add to what they say to their runs: sent again, sent too late, and waiting
//! for a yw that takes none.

use yw_domain::item::{FileName, FileRefused, SendingKey};
use yw_domain::run::wishes::{TakesWithWords, WishKinds};
use yw_domain::run::words::{PictureKeys, RunWords, WordPicture, WordPictures};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use super::testing::Env;
use super::*;
use crate::error::{AppError, RunWordsRefused};

/// A run of Bob's that an agent works on, in a project whose files hold 100 bytes at most.
struct Scene {
    env: Env,
    app: UseCases,
}

/// A PNG picture of this many bytes.
fn shot(length: usize) -> Vec<u8> {
    let mut content = b"\x89PNG\r\n\x1a\n".to_vec();
    content.resize(length, 0);
    content
}

fn run() -> RunKey {
    RunKey::parse("r-0123456789ab").unwrap()
}

fn named(key: &str, name: &str) -> NewWordPicture {
    NewWordPicture {
        run: run(),
        key: SendingKey::parse(key).unwrap(),
        name: FileName::parse(name).unwrap(),
    }
}

impl Scene {
    async fn new() -> Self {
        let env = Env::new().await;
        let app = UseCases::new(&Dependencies {
            files_limit: 100,
            ..env.deps.clone()
        });
        let scene = Self { env, app };
        scene.comes_to(1, RunState::Implementing).await;
        scene
    }

    async fn comes_to(&self, seq: u64, state: RunState) {
        let of_item = RunItem {
            item: self.env.item("gh:acme/widgets#7").await,
            claimed_at: None,
        };
        let report = RunReport {
            seq,
            standing: RunStanding {
                state,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![of_item]).unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        };
        let reports = &self.app.reported_runs;
        let bob = &self.env.bob.actor;
        reports.report(bob, run(), report).await.unwrap();
    }

    async fn announce(
        &self,
        picture: &NewWordPicture,
        size: Option<u64>,
    ) -> Result<Option<WordPicture>, AppError> {
        let pictures = &self.app.word_pictures;
        pictures.announce(&self.env.bob.actor, picture, size).await
    }

    async fn keep(
        &self,
        picture: NewWordPicture,
        length: usize,
    ) -> Result<WordPictureMade, AppError> {
        let pictures = &self.app.word_pictures;
        let content = shot(length);
        pictures.keep(&self.env.bob.actor, picture, content).await
    }
}

#[tokio::test]
async fn a_picture_sent_again_is_the_one_kept_whatever_became_of_the_run_and_of_the_room() {
    let scene = Scene::new().await;
    let cart = named("p-1", "cart.png");
    let made = scene.keep(cart.clone(), 100).await.unwrap();
    assert!(!made.existing);
    scene.comes_to(2, RunState::Merged).await;
    scene.env.move_away(None).await;

    let known = scene.announce(&cart, Some(100)).await.unwrap();
    assert_eq!(known.as_ref(), Some(&made.picture));
    let unsaid = scene.announce(&cart, None).await.unwrap();
    assert_eq!(unsaid, None, "what comes may be another picture");
    let again = scene.keep(cart, 100).await.unwrap();
    assert_eq!((again.picture, again.existing), (made.picture, true));
}

#[tokio::test]
async fn a_key_is_that_of_one_picture() {
    let scene = Scene::new().await;
    scene.keep(named("p-1", "cart.png"), 50).await.unwrap();
    let renamed = scene.announce(&named("p-1", "bill.png"), None).await;
    let shorter = scene.announce(&named("p-1", "cart.png"), Some(49)).await;
    for announced in [renamed, shorter] {
        let refused = announced.unwrap_err();
        let is_taken = matches!(refused, AppError::File(FileRefused::KeyTaken));
        assert!(is_taken, "{refused:?}");
    }
    let sent = scene.keep(named("p-1", "cart.png"), 49).await.unwrap_err();
    let is_taken = matches!(sent, AppError::File(FileRefused::KeyTaken));
    assert!(is_taken, "{sent:?}");
}

#[tokio::test]
async fn no_new_picture_is_taken_for_a_run_that_is_over_or_in_a_project_that_moved_away() {
    let scene = Scene::new().await;
    scene.comes_to(2, RunState::Stopped).await;
    let cart = named("p-1", "cart.png");
    let late = scene.announce(&cart, None).await.unwrap_err();
    let is_over = matches!(late, AppError::RunWords(RunWordsRefused::Over { .. }));
    assert!(is_over, "{late:?}");

    let scene = Scene::new().await;
    scene.env.move_away(None).await;
    let away = scene.announce(&cart, None).await.unwrap_err();
    assert!(away.takes_no_changes(), "{away:?}");
}

#[tokio::test]
async fn a_yw_that_takes_no_pictures_gets_no_words_with_one_where_nothing_can_be_noted_too() {
    let scene = Scene::new().await;
    let (words, bob) = (&scene.app.run_words, &scene.env.bob.actor);
    let made = scene.keep(named("p-1", "cart.png"), 50).await.unwrap();
    let key = made.picture.key.clone();
    let saying = Saying {
        key: SendingKey::parse("w-1").unwrap(),
        text: RunWords::parse("Like this.").unwrap(),
        pictures: Some(PictureKeys::new(vec![key]).unwrap()),
        instead_of: None,
        wish: None,
    };
    words.say(bob, run(), saying).await.unwrap();
    scene.env.move_away(None).await;
    let [older, newer] = [false, true].map(|pictures| TakesWithWords {
        pictures,
        wishes: WishKinds::default(),
    });
    assert_eq!(words.waiting(bob, run(), &older).await.unwrap(), None);
    let given = words.hand_over(bob, run(), &older, None).await.unwrap();
    assert_eq!(given, None);
    let read = words.waiting(bob, run(), &newer).await.unwrap().unwrap();
    let shown = WordPictures::new(vec![made.picture]).unwrap();
    assert_eq!(read.pictures, shown);
}
