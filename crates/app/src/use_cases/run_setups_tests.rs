//! What a member asks of how the runs of their machine work, and who hears of it.

use yw_domain::ids::SetupAskId;
use yw_domain::run::candidates::CandidateWant;
use yw_domain::run::setup::{SetupAnswer, SetupAsk, SetupClosed, SetupRefusal};

use super::*;

const NO_FILE: SetupAnswer = SetupAnswer::Closed(SetupClosed::NoFile);

impl Scene {
    async fn asks_setup(&self, who: &Person, digit: char) -> Result<SetupAskId, AppError> {
        let read = SetupWant::Read;
        self.setups.ask(&who.actor, checkout(digit), read).await
    }

    fn says_setup(
        &self,
        who: &Person,
        id: SetupAskId,
        answer: SetupAnswer,
    ) -> Result<(), AppError> {
        self.setups.answer(&who.actor, &checkout('a'), id, answer)
    }

    fn reads_setup(&self, who: &Person, id: SetupAskId) -> Result<Option<SetupAnswer>, AppError> {
        self.setups.read(&who.actor, &checkout('a'), id)
    }
}

#[tokio::test]
async fn what_is_asked_of_a_checkout_is_given_to_it_alone_and_answered_to_its_member() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    scene.hears(alice, 'b', "alice-mac").await;
    let id = scene.asks_setup(alice, 'a').await.unwrap();
    let asked = SetupAsk {
        id,
        checkout: checkout('a'),
        want: SetupWant::Read,
    };
    let given = async |who, digit| scene.hears(who, digit, "alice-mac").await.setup_asks;
    assert_eq!(given(alice, 'b').await, []);
    assert_eq!(given(bob, 'a').await, []);
    assert_eq!(given(alice, 'a').await, [asked]);

    let refused = SetupAnswer::Refused(SetupRefusal::Linked);
    for (who, answer) in [(alice, refused), (bob, NO_FILE)] {
        assert_eq!(code(scene.says_setup(who, id, answer)), "not_found");
    }
    assert_eq!(scene.reads_setup(alice, id).unwrap(), None);
    scene.says_setup(alice, id, NO_FILE).unwrap();
    assert_eq!(scene.reads_setup(alice, id).unwrap(), Some(NO_FILE));
    assert_eq!(code(scene.reads_setup(bob, id)), "not_found");
    assert_eq!(given(alice, 'a').await, []);
    scene.env.advance(Duration::minutes(1));
    assert_eq!(scene.setups.forget(), 1);
}

#[tokio::test]
async fn a_checkout_of_another_member_is_refused_as_one_there_is_not() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    scene.hears(bob, 'b', "bob-mac").await;
    let none = refusal(scene.asks_setup(alice, 'c').await);
    assert_eq!(none.0, "nobody_listens");
    // Alice is an admin, which changes nothing.
    assert_eq!(refusal(scene.asks_setup(alice, 'b').await), none);
    let bot = &scene.env.importer;
    let by_bot = scene.setups.ask(bot, checkout('b'), SetupWant::Read).await;
    assert_eq!(code(by_bot), "forbidden");
    scene.env.advance(Duration::seconds(46));
    assert_eq!(refusal(scene.asks_setup(bob, 'b').await), none);
}

#[tokio::test]
async fn a_machine_whose_yw_does_not_do_what_is_asked_is_named_as_too_old() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let older = ListenInput {
        shows_setup: false,
        ..says('a', "alice-mac")
    };
    scene.env.advance(Duration::seconds(1));
    let heard = scene.listeners.listen(&alice.actor, older).await;
    heard.unwrap();
    let end = scene
        .setups
        .ask(&alice.actor, checkout('a'), SetupWant::End);
    let look = SetupWant::Candidates {
        candidates: CandidateWant::Look { candidate: None },
    };
    let look = scene.setups.ask(&alice.actor, checkout('a'), look);
    for (asked, why) in [
        (scene.asks_setup(alice, 'a').await, "run_setup_unsupported"),
        (end.await, "end_unsupported"),
        (look.await, "candidates_unsupported"),
    ] {
        let (code, said) = refusal(asked);
        assert_eq!(code, why);
        assert!(said.contains("alice-mac"), "{said}");
    }
}

#[tokio::test]
async fn whoever_asked_a_checkout_to_end_hears_that_it_left_and_the_next_one_there_is_not_asked() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let listens = async || {
        let said = ListenInput {
            ends_and_checks: true,
            ..says('a', "alice-mac")
        };
        let heard = scene.listeners.listen(&alice.actor, said).await;
        heard.unwrap().setup_asks
    };
    listens().await;
    let end = scene
        .setups
        .ask(&alice.actor, checkout('a'), SetupWant::End);
    let end = end.await.unwrap();
    let read = scene.asks_setup(alice, 'a').await.unwrap();
    let left = scene.listeners.leave(&alice.actor, &checkout('a')).await;
    left.unwrap();
    assert_eq!(
        scene.reads_setup(alice, end).unwrap(),
        Some(SetupAnswer::Ends)
    );
    let given = listens().await.into_iter().map(|asked| asked.id);
    assert_eq!(given.collect::<Vec<_>>(), [read]);

    // One more asks while the listener leaves, and is heard only after it left.
    let late = scene
        .setups
        .ask(&alice.actor, checkout('a'), SetupWant::End);
    let late = late.await.unwrap();
    let mut tx = scene.env.deps.store.begin().await.unwrap();
    let left = checkout('a');
    let gone = tx.delete_run_listener(scene.env.project, alice.actor.member, &left);
    gone.await.unwrap();
    tx.commit().await.unwrap();
    let given = listens().await.into_iter().map(|asked| asked.id);
    assert_eq!(given.collect::<Vec<_>>(), [read]);
    assert_eq!(
        scene.reads_setup(alice, late).unwrap(),
        Some(SetupAnswer::Ends)
    );
}

#[tokio::test]
async fn a_checkout_is_asked_for_files_when_it_names_them_whether_or_not_it_shows_its_setup() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let files = SetupWant::Files { sought: None };
    for (names_files, wanted, why) in [
        (true, SetupWant::Read, "run_setup_unsupported"),
        (false, files.clone(), "files_unsupported"),
    ] {
        let said = ListenInput {
            shows_setup: !names_files,
            names_files,
            ..says('a', "alice-mac")
        };
        scene.listeners.listen(&alice.actor, said).await.unwrap();
        let asks = async |want| scene.setups.ask(&alice.actor, checkout('a'), want).await;
        let (code, told) = refusal(asks(wanted).await);
        assert_eq!(code, why);
        assert!(told.contains("alice-mac"), "{told}");
        let able = if names_files {
            files.clone()
        } else {
            SetupWant::Read
        };
        asks(able).await.unwrap();
    }
}

#[tokio::test]
async fn an_ask_beyond_sixteen_takes_the_place_of_an_answered_one_before_that_of_one_that_waits() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let mut asked = Vec::new();
    for _ in 0..16 {
        asked.push(scene.asks_setup(alice, 'a').await.unwrap());
    }
    let (first, answered) = (asked[0], [asked[1], asked[2]]);
    for id in answered {
        scene.says_setup(alice, id, NO_FILE).unwrap();
    }
    let is_kept = |id| scene.reads_setup(alice, id).is_ok();
    let mut kept = Vec::new();
    for _ in 0..3 {
        scene.asks_setup(alice, 'a').await.unwrap();
        kept.push([first, answered[0], answered[1]].map(is_kept));
    }
    assert_eq!(
        kept,
        [
            [true, false, true],
            [true, false, false],
            [false, false, false],
        ],
        "the first that waits, and the two that were answered"
    );
}
