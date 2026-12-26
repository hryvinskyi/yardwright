//! What a member asks of the machine of a run, and who hears of it.

use yw_domain::ids::RunAskId;
use yw_domain::run::ask::{MachineAnswer, RunAsk, RunWant};
use yw_domain::run::output::{OutputNumber, OutputPart, OutputPlace, RunOutputs, WantedOutput};
use yw_domain::run::tree::{OpenedTree, RunTrees};

use super::*;

/// An answer that holds this text.
fn answer(text: &str) -> MachineAnswer {
    MachineAnswer::Outputs {
        outputs: RunOutputs::default(),
        part: Some(OutputPart::of(OutputNumber::FIRST, 0, text.as_bytes()).unwrap()),
    }
}

/// The end of the first output.
fn end() -> RunWant {
    RunWant::Outputs {
        part: Some(WantedOutput {
            number: OutputNumber::FIRST,
            place: OutputPlace::End,
        }),
    }
}

impl Scene {
    /// Alice listens on alice-mac, where a run of hers works.
    async fn with_a_run() -> Self {
        let scene = Self::new().await;
        let item = scene.env.item("gh:acme/widgets#42").await;
        let (alice, works) = (&scene.env.alice, RunState::Implementing);
        let host = Some("alice-mac");
        scene.reported(alice, KEY, item, works, host).await;
        scene
    }

    async fn ask(&self, who: &Person) -> Result<RunAskId, AppError> {
        self.asking.ask(&who.actor, key(KEY), end()).await
    }

    fn answered(&self, who: &Person, id: RunAskId, text: &str) -> Result<(), AppError> {
        let run = key(KEY);
        self.asking.answer(&who.actor, &run, id, answer(text))
    }

    fn read(&self, who: &Person, id: RunAskId) -> Result<Option<MachineAnswer>, AppError> {
        self.asking.read(&who.actor, &key(KEY), id)
    }

    /// The asks the checkout `digit` of `who` is given.
    async fn given(&self, who: &Person, digit: char, host: &str) -> Vec<RunAskId> {
        let told = self.hears(who, digit, host).await;
        told.asks.iter().map(|ask| ask.id).collect()
    }
}

#[tokio::test]
async fn an_ask_is_given_to_one_checkout_on_the_runs_machine_until_it_is_answered_there() {
    let scene = Scene::with_a_run().await;
    let alice = &scene.env.alice;
    scene.env.advance(Duration::seconds(1));
    scene.hears(alice, 'b', "alice-mac").await;
    let id = scene.ask(alice).await.unwrap();
    assert_eq!(scene.given(alice, 'a', "alice-mac").await, []);
    assert_eq!(scene.given(&scene.env.bob, 'b', "bob-mac").await, []);
    let asked = RunAsk {
        id,
        run: key(KEY),
        want: end(),
    };
    for _ in 0..2 {
        let told = scene.hears(alice, 'b', "alice-mac").await;
        assert_eq!(told.asks, std::slice::from_ref(&asked));
    }
    assert_eq!(scene.read(alice, id).unwrap(), None);

    scene.answered(alice, id, "6 passed").unwrap();
    scene.answered(alice, id, "said again").unwrap();
    assert_eq!(scene.read(alice, id).unwrap(), Some(answer("6 passed")));
    assert_eq!(scene.given(alice, 'b', "alice-mac").await, []);
}

#[tokio::test]
async fn to_another_member_neither_the_run_nor_what_is_asked_of_it_exists() {
    let scene = Scene::with_a_run().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    scene.hears(bob, 'b', "alice-mac").await;
    let id = scene.ask(alice).await.unwrap();
    assert_eq!(code(scene.ask(bob).await), "not_found");
    assert_eq!(code(scene.read(bob, id)), "not_found");
    assert_eq!(code(scene.answered(bob, id, "nothing to see")), "not_found");
    assert_eq!(scene.read(alice, id).unwrap(), None);
    let elsewhere = scene.asking.read(&alice.actor, &key(OTHER_KEY), id);
    assert_eq!(code(elsewhere), "not_found");
}

#[tokio::test]
async fn nobody_is_asked_while_no_checkout_listens_on_the_runs_machine() {
    let scene = Scene::with_a_run().await;
    let alice = &scene.env.alice;
    scene.env.advance(Duration::seconds(46));
    scene.hears(alice, 'b', "alice-air").await;
    let silent = refusal(scene.ask(alice).await);
    assert_eq!(silent.0, "nobody_listens");
    assert!(silent.1.contains("alice-mac"), "{}", silent.1);
}

#[tokio::test]
async fn an_ask_is_kept_for_a_minute_and_gives_way_to_the_sixteenth_after_it() {
    let scene = Scene::with_a_run().await;
    let alice = &scene.env.alice;
    let first = scene.ask(alice).await.unwrap();
    let second = scene.ask(alice).await.unwrap();
    scene.answered(alice, second, "6 passed").unwrap();
    for _ in 0..14 {
        scene.ask(alice).await.unwrap();
    }
    assert_eq!(scene.read(alice, first).unwrap(), None);
    let last = scene.ask(alice).await.unwrap();
    assert_eq!(code(scene.read(alice, first)), "not_found");
    assert_eq!(scene.read(alice, second).unwrap(), Some(answer("6 passed")));

    scene.env.advance(Duration::seconds(59));
    assert_eq!(scene.read(alice, last).unwrap(), None);
    scene.env.advance(Duration::seconds(1));
    assert_eq!(code(scene.read(alice, last)), "not_found");
    assert_eq!(code(scene.answered(alice, last, "late")), "not_found");
}

#[tokio::test]
async fn what_a_machine_answered_is_forgotten_also_when_nobody_asks_again() {
    let scene = Scene::with_a_run().await;
    let alice = &scene.env.alice;
    let id = scene.ask(alice).await.unwrap();
    scene.answered(alice, id, "6 passed").unwrap();
    scene.env.advance(Duration::seconds(59));
    assert_eq!(scene.asking.forget(), 0);
    scene.env.advance(Duration::seconds(1));
    assert_eq!(scene.asking.forget(), 1);
    assert_eq!(scene.asking.forget(), 0);
}

#[tokio::test]
async fn what_answers_something_else_is_not_the_answer() {
    let scene = Scene::with_a_run().await;
    let alice = &scene.env.alice;
    let trees = MachineAnswer::Trees {
        trees: RunTrees {
            own: None,
            opened: OpenedTree::Closed { why: None },
        },
    };
    let says = |id, answer: &MachineAnswer| {
        let run = key(KEY);
        scene.asking.answer(&alice.actor, &run, id, answer.clone())
    };
    let printed = scene.ask(alice).await.unwrap();
    assert_eq!(code(says(printed, &trees)), "not_found");
    assert_eq!(scene.read(alice, printed).unwrap(), None);
    for want in [RunWant::Trees, RunWant::OpenTree, RunWant::CloseTree] {
        let asked = scene.asking.ask(&alice.actor, key(KEY), want).await;
        let id = asked.unwrap();
        assert_eq!(code(says(id, &answer("6 passed"))), "not_found", "{want:?}");
        says(id, &trees).unwrap();
        assert_eq!(scene.read(alice, id).unwrap(), Some(trees.clone()));
    }
}
