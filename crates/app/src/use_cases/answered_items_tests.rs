//! Which items wait for their person with the answer of a run, on the application's fakes.

use std::collections::BTreeSet;

use time::Duration;

use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::{ChangeReason, HoldText, ItemMilestone, Reaches, SendingKey};
use yw_domain::run::{
    RunItem, RunItems, RunKey, RunReport, RunStanding, RunState, answered_hold_key,
};

use super::testing::{Env, Person};
use super::*;

const FIRST: &str = "r-0123456789ab";
const SECOND: &str = "r-ba9876543210";

fn key(run: &str) -> RunKey {
    RunKey::parse(run).unwrap()
}

/// The hold that the command line of `run` asks for.
fn of_answer(run: &str) -> SendingKey {
    answered_hold_key(&key(run))
}

struct Desk {
    env: Env,
}

impl Desk {
    async fn new() -> Self {
        Self {
            env: Env::new().await,
        }
    }

    /// bob's run, started a minute after what came before it, is in `state` on these items.
    async fn run(&self, run: &str, state: RunState, items: &[ItemId]) {
        self.env.advance(Duration::minutes(1));
        let items = items.iter().map(|item| RunItem {
            item: *item,
            claimed_at: None,
        });
        let report = RunReport {
            seq: 1,
            standing: RunStanding {
                state,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(items.collect()).unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        };
        let runs = ReportedRuns::new(&self.env.deps);
        let bob = &self.env.bob.actor;
        runs.report(bob, key(run), report).await.unwrap();
    }

    async fn hold(&self, who: &Person, item: ItemId, wait: HoldAsk, key: &SendingKey) -> HoldId {
        let hold = HoldItemInput {
            item,
            wait,
            text: HoldText::parse("Read the answer").unwrap(),
            source_key: None,
        };
        let holds = HoldItem::new(&self.env.deps);
        match holds.execute_sent(&who.actor, hold, key).await.unwrap() {
            HoldMade::Held { hold, .. } => hold.id,
            HoldMade::Dependency(_) => panic!("a dependency"),
        }
    }

    /// The hold for a person that bob's `run` puts on `item` with its answer.
    async fn answer(&self, run: &str, item: ItemId) -> HoldId {
        let bob = &self.env.bob;
        self.hold(bob, item, HoldAsk::NeedsPerson, &of_answer(run))
            .await
    }

    /// The items among these that wait with an answer, as alice reads them: the item, the run and
    /// the hold.
    async fn waiting(&self, items: &[ItemId]) -> Vec<(ItemId, String, HoldId)> {
        let alice = &self.env.alice.actor;
        let asked: BTreeSet<_> = items.iter().copied().collect();
        let runs = ReportedRuns::new(&self.env.deps);
        let runs = runs.on_items(alice, &asked).await.unwrap();
        let answered = AnsweredItems::new(&self.env.deps);
        let found = answered.among(alice, &runs).await.unwrap();
        found
            .into_iter()
            .map(|(item, waits)| (item, waits.run.to_string(), waits.hold))
            .collect()
    }
}

#[tokio::test]
async fn an_item_waits_with_a_teammates_answer_until_the_hold_of_it_is_lifted() {
    let desk = Desk::new().await;
    let item = desk.env.item("gh:acme/widgets#7").await;
    desk.run(FIRST, RunState::Answered, &[item]).await;
    assert_eq!(desk.waiting(&[item]).await, []);

    let hold = desk.answer(FIRST, item).await;
    assert_eq!(
        desk.waiting(&[item]).await,
        [(item, FIRST.to_owned(), hold)]
    );

    let lift = LiftHoldInput {
        item,
        hold,
        reason: ChangeReason::parse("It is read").unwrap(),
    };
    let lifts = LiftHold::new(&desk.env.deps);
    lifts.execute(&desk.env.alice.actor, lift).await.unwrap();
    assert_eq!(desk.waiting(&[item]).await, []);
}

#[tokio::test]
async fn only_the_run_started_last_puts_its_item_before_a_person_and_only_when_it_answered() {
    for (second, answers) in [(RunState::Answered, true), (RunState::Stopped, false)] {
        let desk = Desk::new().await;
        let item = desk.env.item("gh:acme/widgets#7").await;
        desk.run(FIRST, RunState::Answered, &[item]).await;
        desk.answer(FIRST, item).await;
        desk.run(SECOND, second, &[item]).await;
        assert_eq!(
            desk.waiting(&[item]).await,
            [],
            "{second}, the first's hold"
        );

        let hold = desk.answer(SECOND, item).await;
        let expected = answers.then(|| (item, SECOND.to_owned(), hold));
        let waiting = desk.waiting(&[item]).await;
        assert_eq!(waiting, Vec::from_iter(expected), "{second}, both holds");
    }
}

#[tokio::test]
async fn of_all_holds_only_the_one_for_a_person_that_the_run_itself_asked_for_counts() {
    let desk = Desk::new().await;
    let item = desk.env.item("gh:acme/widgets#7").await;
    let other = desk.env.item("gh:acme/widgets#8").await;
    let both = [item, other];
    desk.run(FIRST, RunState::Answered, &[item]).await;
    desk.run(SECOND, RunState::Answered, &[other]).await;
    let (alice, bob) = (&desk.env.alice, &desk.env.bob);
    let until_merged = HoldAsk::UntilItem {
        item,
        reaches: Reaches::Milestone(ItemMilestone::Merged),
    };
    let own_key = SendingKey::parse("h-1").unwrap();
    let person = HoldAsk::NeedsPerson;
    desk.hold(bob, item, person.clone(), &own_key).await;
    desk.hold(alice, item, person, &of_answer(FIRST)).await;
    desk.hold(bob, other, until_merged, &of_answer(SECOND))
        .await;
    assert_eq!(desk.waiting(&both).await, []);

    let hold = desk.answer(FIRST, item).await;
    assert_eq!(desk.waiting(&both).await, [(item, FIRST.to_owned(), hold)]);
}

#[tokio::test]
async fn a_run_answers_for_the_item_it_was_started_for_and_not_for_its_further_ones() {
    let desk = Desk::new().await;
    let main = desk.env.item("gh:acme/widgets#7").await;
    let further = desk.env.item("gh:acme/widgets#8").await;
    desk.run(FIRST, RunState::Answered, &[main, further]).await;
    let hold = desk.answer(FIRST, main).await;
    desk.answer(FIRST, further).await;
    let waits = [(main, FIRST.to_owned(), hold)];
    assert_eq!(desk.waiting(&[main, further]).await, waits);

    desk.run(SECOND, RunState::Implementing, &[further, main])
        .await;
    assert_eq!(desk.waiting(&[main, further]).await, waits);
}
