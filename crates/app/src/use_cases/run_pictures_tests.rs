//! The pictures a run's story names: taken from its member's machine, let go with the story, and read
//! by whoever reads that.

use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::event::EventKind;
use yw_domain::ids::ItemId;
use yw_domain::item::FileRefused;
use yw_domain::review::PrRef;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::view::{After, Picture, PictureDigest, PngSize, ShownView, ViewName};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use super::testing::Env;
use super::*;
use crate::actor::Actor;
use crate::error::{AppError, Missing, RunPictureRefused};
use crate::evidence::sha256;
use crate::ports::{PictureStand, PictureStands};

const SIDES: PngSize = PngSize {
    width: 8,
    height: 6,
};

/// A picture of 100 bytes that no other `tag` gives.
fn shot(tag: u8) -> Vec<u8> {
    let mut content = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    content.extend(SIDES.width.to_be_bytes());
    content.extend(SIDES.height.to_be_bytes());
    content.resize(100, tag);
    content
}

fn digest(content: &[u8]) -> PictureDigest {
    PictureDigest::parse(&sha256(content)).unwrap()
}

/// `content` as a story names it, said to be of these sides and this many bytes.
fn said(content: &[u8], size: PngSize, bytes: u64) -> Picture {
    let commit = CommitSha::parse("abc1234").unwrap();
    Picture::new(digest(content), size, bytes, commit).unwrap()
}

fn picture(content: &[u8]) -> Picture {
    said(content, SIDES, 100)
}

/// A story told to everybody or not, with one view for each pair: what it shows before and after.
fn story(title: &str, shared: bool, pairs: &[(&Picture, &Picture)]) -> Option<PublishedStory> {
    let views = pairs.iter().zip(1..).map(|((before, after), number)| {
        let name = ViewName::parse(&format!("view-{number}")).unwrap();
        let (before, after) = (Some((*before).clone()), After::Picture((*after).clone()));
        ShownView::new(name, "", before, after)
    });
    let told = Story::new(title, "Cents get lost.", &[], &[]).unwrap();
    Some(PublishedStory {
        story: told.with_views(views.collect(), ""),
        pull: PrRef::parse("acme/widgets#7").unwrap(),
        shared,
    })
}

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

/// Bob's run on an item, in a project whose files hold as many bytes as asked.
struct Scene {
    env: Env,
    app: UseCases,
    item: ItemId,
    run: RunKey,
}

impl Scene {
    async fn new(files_limit: u64) -> Self {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let app = UseCases::new(&Dependencies {
            files_limit,
            ..env.deps.clone()
        });
        let run = key("r-0123456789ab");
        Self {
            env,
            app,
            item,
            run,
        }
    }

    /// Reports that the run is over with this story. Answers the pictures the server lacks.
    async fn report(&self, seq: u64, story: Option<PublishedStory>) -> Vec<PictureDigest> {
        let of_item = RunItem {
            item: self.item,
            claimed_at: None,
        };
        let report = RunReport {
            seq,
            standing: RunStanding {
                state: RunState::Merged,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![of_item]).unwrap(),
            machine: None,
            spending: None,
            story,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        };
        let reports = &self.app.reported_runs;
        let taken = reports.report(&self.env.bob.actor, self.run.clone(), report);
        taken.await.unwrap().wanted
    }

    async fn announce(&self, content: &[u8]) -> Result<PictureAnnounced, AppError> {
        let (pictures, bob) = (&self.app.run_pictures, &self.env.bob.actor);
        let sha256 = digest(content);
        pictures.announce(bob, self.run.clone(), &sha256).await
    }

    async fn keep(&self, content: &[u8]) -> Result<(), AppError> {
        let sha256 = digest(content);
        self.keep_as(&sha256, content).await
    }

    async fn keep_as(&self, sha256: &PictureDigest, content: &[u8]) -> Result<(), AppError> {
        let (pictures, bob) = (&self.app.run_pictures, &self.env.bob.actor);
        let content = content.to_vec();
        pictures.keep(bob, self.run.clone(), sha256, content).await
    }

    /// How the pictures of the run stand, as `reader` is told on its item.
    async fn stands(&self, reader: &Actor) -> PictureStands {
        let items = [self.item].into();
        let runs = self.app.reported_runs.on_items(reader, &items);
        runs.await.unwrap().remove(0).pictures
    }

    async fn bob_sees(&self) -> PictureStands {
        self.stands(&self.env.bob.actor).await
    }

    async fn read(&self, reader: &Actor, content: &[u8]) -> Result<Vec<u8>, AppError> {
        let (pictures, sha256) = (&self.app.run_pictures, digest(content));
        let found = pictures.find(reader, &self.run, &sha256).await;
        let read = pictures.read(reader, &self.run, &sha256).await;
        assert_eq!(found.is_ok(), read.is_ok(), "{found:?}, {read:?}");
        read
    }
}

fn refused(answer: Result<impl std::fmt::Debug, AppError>) -> RunPictureRefused {
    match answer {
        Err(AppError::RunPicture(refused)) => refused,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn bytes_other_than_those_the_story_names_are_refused_and_nothing_is_kept() {
    let scene = Scene::new(1000).await;
    let [named, wider, higher, longer, stranger] = [1, 2, 3, 4, 5].map(shot);
    let text = vec![b'a'; 100];
    let (width, height) = (SIDES.width, SIDES.height);
    let sides = |width, height| PngSize { width, height };
    let told = story(
        "Round the bill",
        true,
        &[
            (
                &picture(&named),
                &said(&wider, sides(width + 1, height), 100),
            ),
            (
                &said(&higher, sides(width, height + 1), 100),
                &said(&longer, SIDES, 101),
            ),
            (&picture(&named), &picture(&text)),
        ],
    );
    scene.report(1, told).await;

    assert_eq!(
        refused(scene.announce(&stranger).await),
        RunPictureRefused::NotNamed
    );
    for (case, sha256, content, expected) in [
        ("unnamed", &stranger, &stranger, RunPictureRefused::NotNamed),
        (
            "other bytes",
            &named,
            &stranger,
            RunPictureRefused::Mismatch,
        ),
        ("its width", &wider, &wider, RunPictureRefused::Mismatch),
        ("its height", &higher, &higher, RunPictureRefused::Mismatch),
        ("its size", &longer, &longer, RunPictureRefused::Mismatch),
        ("a text", &text, &text, RunPictureRefused::NotAPicture),
    ] {
        let answer = scene.keep_as(&digest(sha256), content).await;
        assert_eq!(refused(answer), expected, "{case}");
    }
    assert_eq!(scene.bob_sees().await, PictureStands::new());
    scene.keep(&named).await.unwrap();
    let kept = PictureStands::from([(digest(&named), PictureStand::Kept)]);
    assert_eq!(scene.bob_sees().await, kept);
}

#[tokio::test]
async fn only_the_member_who_runs_it_sends_the_pictures_of_a_run() {
    let scene = Scene::new(1000).await;
    let shot = shot(1);
    let told = story(
        "Round the bill",
        true,
        &[(&picture(&shot), &picture(&shot))],
    );
    scene.report(1, told).await;
    let (pictures, sha256) = (&scene.app.run_pictures, digest(&shot));
    let absent = key("r-ba9876543210");
    for (who, run) in [
        (&scene.env.alice.actor, &scene.run),
        (&scene.env.bob.actor, &absent),
    ] {
        let words = AppError::NotFound(Missing::Run(run.clone())).to_string();
        let announced = pictures.announce(who, run.clone(), &sha256).await;
        assert_eq!(announced.unwrap_err().to_string(), words);
        let kept = pictures.keep(who, run.clone(), &sha256, shot.clone()).await;
        assert_eq!(kept.unwrap_err().to_string(), words);
    }
    let importer = &scene.env.importer;
    let announced = pictures.announce(importer, scene.run.clone(), &sha256);
    assert!(matches!(announced.await, Err(AppError::Forbidden)));
}

#[tokio::test]
async fn a_picture_there_is_no_room_for_is_marked_and_wanted_again_for_another_story_alone() {
    for is_read_first in [false, true] {
        let scene = Scene::new(250).await;
        let [first, second, third] = [1, 2, 3].map(shot);
        let pictures = [&first, &second, &third].map(|content| picture(content));
        let [a, b, c] = &pictures;
        let told = || story("Round the bill", true, &[(a, b), (a, c)]);
        let wanted = scene.report(1, told()).await;
        assert_eq!(wanted, pictures.each_ref().map(|p| p.sha256().clone()));
        for content in [&first, &second] {
            scene.keep(content).await.unwrap();
        }
        for time in ["at first", "sent again"] {
            let answer = if is_read_first {
                scene.keep(&third).await
            } else {
                scene.announce(&third).await.map(|_| ())
            };
            assert!(
                matches!(
                    answer,
                    Err(AppError::File(FileRefused::Full {
                        limit: 250,
                        used: 200
                    }))
                ),
                "{time}: {answer:?}"
            );
            let stand = scene.bob_sees().await.remove(c.sha256());
            assert_eq!(stand, Some(PictureStand::NoRoom), "{time}");
        }
        assert_eq!(scene.report(2, told()).await, []);

        let another = story("Round every bill", true, &[(b, c)]);
        assert_eq!(scene.report(3, another).await, [c.sha256().clone()]);
        let answer = scene.announce(&third).await.unwrap();
        assert_eq!(answer, PictureAnnounced::Awaited);
        scene.keep(&third).await.unwrap();
        let stand = scene.bob_sees().await.remove(c.sha256());
        assert_eq!(stand, Some(PictureStand::Kept));
    }
}

#[tokio::test]
async fn a_report_lets_go_of_the_pictures_its_story_names_no_more_and_of_no_others() {
    let scene = Scene::new(1000).await;
    let [before, after, later] = [1, 2, 3].map(shot);
    let (a, b, c) = (picture(&before), picture(&after), picture(&later));
    let first = || story("Round the bill", true, &[(&a, &b)]);
    let wanted = scene.report(1, first()).await;
    assert_eq!(wanted, [a.sha256().clone(), b.sha256().clone()]);
    for content in [&before, &after] {
        scene.keep(content).await.unwrap();
    }
    let both = PictureStands::from([&a, &b].map(|p| (p.sha256().clone(), PictureStand::Kept)));
    assert_eq!(scene.report(2, first()).await, []);
    assert_eq!(scene.bob_sees().await, both);

    let second = || story("Round the bill", true, &[(&a, &c)]);
    assert_eq!(scene.report(3, second()).await, [c.sha256().clone()]);
    // The report that came already is asked about in the same words.
    assert_eq!(scene.report(3, second()).await, [c.sha256().clone()]);
    let one = PictureStands::from([(a.sha256().clone(), PictureStand::Kept)]);
    assert_eq!(scene.bob_sees().await, one);

    assert_eq!(scene.report(4, None).await, []);
    let wanted = scene.report(5, first()).await;
    assert_eq!(wanted, [a.sha256().clone(), b.sha256().clone()]);
}

#[tokio::test]
async fn the_board_hears_once_when_no_picture_is_awaited_any_more() {
    let scene = Scene::new(250).await;
    let shots = [1, 2, 3].map(shot);
    let [a, b, c] = shots.each_ref().map(|content| picture(content));
    let told = story("Round the bill", true, &[(&a, &b), (&a, &c)]);
    scene.report(1, told).await;
    let before = scene.env.events().await.len();
    let mut heard = Vec::new();
    for content in [&shots[0], &shots[1], &shots[2], &shots[2], &shots[0]] {
        let _ = scene.keep(content).await;
        let told = scene.env.kinds_after(before).await;
        let moved = told
            .iter()
            .filter(|kind| matches!(kind, EventKind::RunMoved(_)));
        heard.push(moved.count());
    }
    assert_eq!(heard, [0, 0, 1, 1, 1]);
}

#[tokio::test]
async fn whoever_reads_the_story_reads_its_pictures_and_to_others_there_are_none() {
    let scene = Scene::new(1000).await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let [named, other, awaited] = [1, 2, 3].map(shot);
    let pair = (picture(&named), picture(&awaited));
    let told = |shared| story("Round the bill", shared, &[(&pair.0, &pair.1)]);
    let absent =
        |content: &[u8]| AppError::NotFound(Missing::RunPicture(digest(content))).to_string();
    for (seq, shared) in [(1, false), (2, true)] {
        scene.report(seq, told(shared)).await;
        scene.keep(&named).await.unwrap();
        assert_eq!(scene.read(bob, &named).await.unwrap(), named);
        for unread in [&other, &awaited] {
            let missing = scene.read(bob, unread).await.unwrap_err();
            assert_eq!(missing.to_string(), absent(unread));
        }
        let hers = scene.read(alice, &named).await;
        if shared {
            assert_eq!(hers.unwrap(), named);
            assert_eq!(scene.stands(alice).await, scene.bob_sees().await);
        } else {
            assert_eq!(hers.unwrap_err().to_string(), absent(&named));
            assert_eq!(scene.stands(alice).await, PictureStands::new());
        }
    }
}

#[tokio::test]
async fn a_picture_let_go_by_its_date_is_neither_wanted_nor_taken_again() {
    let scene = Scene::new(1000).await;
    let shot = shot(1);
    let pair = picture(&shot);
    let told = || story("Round the bill", true, &[(&pair, &pair)]);
    scene.report(1, told()).await;
    scene.keep(&shot).await.unwrap();
    scene.env.advance(Duration::days(31));
    let pruned = scene.app.prune.execute().await.unwrap();
    assert!(pruned.failed.is_empty(), "{:?}", pruned.failed);
    let old = PictureStands::from([(digest(&shot), PictureStand::Old)]);
    assert_eq!(scene.bob_sees().await, old);

    assert_eq!(scene.report(2, told()).await, []);
    let answer = scene.announce(&shot).await.unwrap();
    assert_eq!(answer, PictureAnnounced::Settled);
    scene.keep(&shot).await.unwrap();
    assert_eq!(scene.bob_sees().await, old);
    let gone = scene.read(&scene.env.bob.actor, &shot).await;
    assert!(matches!(
        gone,
        Err(AppError::NotFound(Missing::RunPicture(_)))
    ));
}
