//! What a member asks of their own machines from the browser, and what those machines are given of
//! it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::Duration;

use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, RunAskId, RunOrderId};
use yw_domain::item::{ChangeReason, DropReason, FileName, NoteFiles, NoteText, SendingKey, Title};
use yw_domain::repo::RepoId;
use yw_domain::report::MachineId;
use yw_domain::run::agents::{AgentChoice, MachineAgents, ProfileName, Profiles};
use yw_domain::run::ask::RunWant;
use yw_domain::run::listener::{RestingRuns, RunMachine};
use yw_domain::run::order::{OrderStanding, OrderState, Wanted};
use yw_domain::run::pipeline::{
    AnswerOnly, MachinePipelines, PipelineChoice, PipelineName, PipelineTitle,
};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReason, RunReport, RunStanding, RunState};
use yw_domain::session::HostName;

use super::testing::{Env, Person, SETTINGS, checkout, set_ends};
use super::*;
use crate::AppError;
use crate::actor::Actor;
use crate::asks::{RunAsks, SetupAsks};
use crate::evidence::digest_of_item;
use yw_domain::run::setup::SetupWant;

const KEY: &str = "r-0123456789ab";
const OTHER_KEY: &str = "r-ba9876543210";

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

/// The machine of this name; two names are two machines.
fn machine(host: &str) -> RunMachine {
    RunMachine {
        id: MachineId::from_bits(host.bytes().map(u128::from).sum()),
        host: HostName::parse(host).unwrap(),
    }
}

/// What the checkout `digit` on `host` says while it listens.
fn says(digit: char, host: &str) -> ListenInput {
    ListenInput {
        checkout: checkout(digit),
        machine: machine(host),
        repository: RepoId::parse("web").unwrap(),
        room: 3,
        resting: RestingRuns::default(),
        lacks: std::collections::BTreeSet::new(),
        agents: None,
        pipelines: None,
        answer_only: AnswerOnly::default(),
        shows_setup: true,
        takes_commands: false,
        names_files: false,
        begins_from: false,
        ends_and_checks: false,
        keeps_candidates: false,
        version: None,
    }
}

struct Scene {
    env: Env,
    listeners: RunListeners,
    orders: RunOrders,
    asking: RunAsking,
    setups: RunSetups,
}

impl Scene {
    /// Alice listens in the checkout `a` on alice-mac.
    async fn new() -> Self {
        let env = Env::with_settings(SETTINGS).await;
        let asks = Arc::new(RunAsks::default());
        let setup_asks = Arc::new(SetupAsks::default());
        let scene = Self {
            listeners: RunListeners::new(&env.deps, asks.clone(), setup_asks.clone()),
            orders: RunOrders::new(&env.deps),
            asking: RunAsking::new(&env.deps, asks),
            setups: RunSetups::new(&env.deps, setup_asks),
            env,
        };
        scene.hears(&scene.env.alice, 'a', "alice-mac").await;
        scene
    }

    async fn hears(&self, who: &Person, digit: char, host: &str) -> ListenerOrders {
        let said = says(digit, host);
        self.listeners.listen(&who.actor, said).await.unwrap()
    }

    async fn place(&self, who: &Person, ask: RunOrderAsk) -> Result<ShownOrder, AppError> {
        self.orders.place(&who.actor, ask).await
    }

    /// A run of the item, as it reads now, in the checkout `a`.
    async fn start(&self, item: ItemId) -> RunOrderAsk {
        self.start_in(item, 'a').await
    }

    async fn start_in(&self, item: ItemId, digit: char) -> RunOrderAsk {
        let mut tx = self.env.deps.store.read().await.unwrap();
        let state = tx.item_state(self.env.project, item).await.unwrap();
        let files = tx.files_of(self.env.project, item).await.unwrap();
        RunOrderAsk::Start {
            item,
            areas: vec!["billing".to_owned()],
            listener: checkout(digit),
            seen: digest_of_item(&state.unwrap(), &files).unwrap(),
            base: None,
            profile: None,
            pipeline: None,
            from: None,
            branch: None,
            opens: None,
        }
    }

    /// Bob gives the item another title.
    async fn renamed(&self, item: ItemId, title: &str) {
        let edit = EditItemInput {
            title: Some(Title::parse(title).unwrap()),
            ..EditItemInput::new(item, ChangeReason::parse("it was unclear").unwrap())
        };
        let edits = EditItem::new(&self.env.deps);
        edits.execute(&self.env.bob.actor, edit).await.unwrap();
    }

    /// Bob attaches a file to the item.
    async fn given_a_file(&self, item: ItemId) {
        let input = AttachFileInput {
            item,
            name: FileName::parse("steps.txt").unwrap(),
            key: SendingKey::parse("steps").unwrap(),
            draft: false,
        };
        let attach = AttachFile::new(&self.env.deps);
        let made = attach.execute(&self.env.bob.actor, input, b"Delete every order".to_vec());
        made.await.unwrap();
    }

    /// Alice asks for a run of the item in the checkout `a`.
    async fn asked_to_start(&self, item: ItemId) -> RunOrderId {
        let placed = self.place(&self.env.alice, self.start(item).await).await;
        placed.unwrap().order.id
    }

    async fn take(&self, id: RunOrderId, run: Option<&str>) -> Result<(), AppError> {
        let alice = &self.env.alice.actor;
        let run = run.map(key);
        self.listeners.take(alice, id, &checkout('a'), run).await
    }

    async fn end(&self, id: RunOrderId, refused: Option<&str>) -> Result<(), AppError> {
        let alice = &self.env.alice.actor;
        let refused = refused.map(|text| RunReason::parse(text).unwrap());
        self.listeners.end(alice, id, &checkout('a'), refused).await
    }

    /// Alice's orders as she is shown them: what each asks, where it stands, and why it was not
    /// done.
    async fn shown(&self) -> Vec<(&'static str, OrderStanding, Option<String>)> {
        let shown = self.orders.shown(&self.env.alice.actor).await.unwrap();
        let told = shown.orders.into_iter().map(|shown| {
            let what = match shown.order.wanted {
                Wanted::Start { .. } => "start",
                Wanted::Stop { .. } => "stop",
                Wanted::Resume { .. } => "resume",
                Wanted::BringInBase { .. } => "bring_in_base",
                Wanted::Publish { .. } => "publish",
                Wanted::Retarget { .. } => "retarget",
                Wanted::GoOnFrom { .. } => "go_on_from",
            };
            let why = match shown.order.state {
                OrderState::Refused { why, .. } => Some(why.to_string()),
                OrderState::Waiting | OrderState::Taken { .. } => None,
            };
            (what, shown.standing, why)
        });
        told.collect()
    }

    /// A machine of `who` reports that their run of the item is in `state`.
    async fn reported(
        &self,
        who: &Person,
        run: &str,
        item: ItemId,
        state: RunState,
        host: Option<&str>,
    ) {
        let report = report(item, state, host);
        let runs = ReportedRuns::new(&self.env.deps);
        runs.report(&who.actor, key(run), report).await.unwrap();
    }

    /// `who` asks the machine of the run [`KEY`] for what `want` says.
    async fn asks_run(&self, who: &Person, want: RunWant) -> Result<RunAskId, AppError> {
        self.asking.ask(&who.actor, key(KEY), want).await
    }

    async fn claimed(&self, who: &Person, item: ItemId) {
        let claim = ClaimItemInput {
            item,
            session: who.session,
            areas: Vec::new(),
            branches: Default::default(),
            wide: None,
            kind: None,
        };
        let claims = ClaimItem::new(&self.env.deps);
        claims.execute(&who.actor, claim).await.unwrap();
    }
}

/// The first report of a run of the item, from the machine `host`.
fn report(item: ItemId, state: RunState, host: Option<&str>) -> RunReport {
    RunReport {
        seq: 1,
        standing: RunStanding {
            state,
            held_up: false,
            round: 1,
            checks: None,
        },
        reason: None,
        items: RunItems::new(vec![RunItem {
            item,
            claimed_at: None,
        }])
        .unwrap(),
        machine: host.map(machine),
        spending: None,
        story: None,
        pipeline: None,
        sessions: None,
        began: None,
        drift: None,
    }
}

fn stop(run: &str) -> RunOrderAsk {
    RunOrderAsk::Stop { run: key(run) }
}

fn resume(run: &str) -> RunOrderAsk {
    RunOrderAsk::Resume { run: key(run) }
}

/// The code and the sentence of a refusal.
fn refusal<T: std::fmt::Debug>(answer: Result<T, AppError>) -> (&'static str, String) {
    let refused = answer.unwrap_err();
    (refused.code(), refused.to_string())
}

fn code<T: std::fmt::Debug>(answer: Result<T, AppError>) -> &'static str {
    refusal(answer).0
}

#[tokio::test]
async fn what_was_asked_waits_once_for_the_listener_chosen_for_it() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    scene.hears(alice, 'b', "alice-air").await;
    let first = scene.env.item("gh:acme/widgets#42").await;
    let second = scene.env.item("gh:acme/widgets#43").await;
    let placed = scene.place(alice, scene.start(first).await).await.unwrap();
    assert_eq!((placed.item, placed.run), (first, None));
    let again = refusal(scene.place(alice, scene.start_in(first, 'b').await).await);
    assert_eq!(again.0, "run_order_open");
    assert!(again.1.contains("alice-mac"), "{}", again.1);
    scene.env.advance(Duration::seconds(1));
    scene.asked_to_start(second).await;

    let given = scene.hears(alice, 'a', "alice-mac").await;
    let items = given.waiting.iter().map(|order| match &order.wanted {
        Wanted::Start { item, areas, .. } => (*item, areas.iter().map(ToString::to_string)),
        Wanted::Stop { .. }
        | Wanted::Resume { .. }
        | Wanted::BringInBase { .. }
        | Wanted::Publish { .. }
        | Wanted::Retarget { .. }
        | Wanted::GoOnFrom { .. } => {
            panic!("a start: {order:?}")
        }
    });
    let items: Vec<(ItemId, Vec<String>)> =
        items.map(|(item, areas)| (item, areas.collect())).collect();
    let billing = || vec!["default:billing".to_owned()];
    assert_eq!(items, [(first, billing()), (second, billing())]);
    let other = scene.hears(alice, 'b', "alice-air").await;
    assert_eq!((other.waiting, other.taken), (Vec::new(), Vec::new()));
    let shown = scene.orders.shown(&alice.actor).await.unwrap();
    let newest_first: Vec<ItemId> = shown.orders.iter().map(|order| order.item).collect();
    assert_eq!(newest_first, [second, first]);
}

#[tokio::test]
async fn a_start_names_only_a_profile_its_machine_names_and_the_machine_is_given_it() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let quick = ProfileName::parse("quick").unwrap();
    let mut ask = scene.start(item).await;
    if let RunOrderAsk::Start { profile, .. } = &mut ask {
        *profile = Some(quick.clone());
    }
    let unknown = refusal(scene.place(alice, ask.clone()).await);
    assert_eq!(unknown.0, "run_profile_unknown");
    assert!(unknown.1.contains("alice-mac names no profile quick"));

    let nobody = AgentChoice::Unready(RunReason::parse("none is installed").unwrap());
    let profiles = BTreeMap::from([(quick.clone(), nobody.clone())]);
    let said = || ListenInput {
        agents: Some(MachineAgents {
            usual: nobody.clone(),
            profiles: Profiles::new(profiles.clone()).unwrap(),
        }),
        ..says('a', "alice-mac")
    };
    let listens = || scene.listeners.listen(&alice.actor, said());
    listens().await.unwrap();
    scene.place(alice, ask).await.unwrap();
    let given = listens().await.unwrap().waiting;
    let [order] = &given[..] else {
        panic!("one order: {given:?}")
    };
    assert!(
        matches!(&order.wanted, Wanted::Start { profile, .. } if *profile == Some(quick)),
        "{order:?}"
    );
}

#[tokio::test]
async fn a_start_names_only_a_pipeline_its_machine_offers_and_the_machine_is_given_it() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let plan = PipelineName::parse("plan").unwrap();
    let mut ask = scene.start(item).await;
    if let RunOrderAsk::Start { pipeline, .. } = &mut ask {
        *pipeline = Some(plan.clone());
    }
    let unknown = refusal(scene.place(alice, ask.clone()).await);
    assert_eq!(unknown.0, "run_pipeline_unknown");
    assert!(unknown.1.contains("alice-mac offers no pipeline plan"));

    let fit = PipelineChoice::Fit(PipelineTitle::parse("A plan first").unwrap());
    let pipelines = BTreeMap::from([(plan.clone(), fit)]);
    let said = || ListenInput {
        pipelines: Some(MachinePipelines::new(pipelines.clone()).unwrap()),
        ..says('a', "alice-mac")
    };
    let listens = || scene.listeners.listen(&alice.actor, said());
    listens().await.unwrap();
    scene.place(alice, ask).await.unwrap();
    let given = listens().await.unwrap().waiting;
    let [order] = &given[..] else {
        panic!("one order: {given:?}")
    };
    assert!(
        matches!(&order.wanted, Wanted::Start { pipeline, .. } if *pipeline == Some(plan)),
        "{order:?}"
    );
}

#[tokio::test]
async fn a_stop_takes_the_place_of_a_waiting_resume_and_stands_against_the_next() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let implementing = RunState::Implementing;
    let host = Some("alice-mac");
    scene.reported(alice, KEY, item, implementing, host).await;
    scene.place(alice, resume(KEY)).await.unwrap();
    let stopping = scene.place(alice, stop(KEY)).await.unwrap();
    assert_eq!((stopping.item, stopping.run), (item, Some(key(KEY))));
    assert_eq!(
        scene.shown().await,
        [("stop", OrderStanding::Waiting, None)]
    );
    let again = scene.place(alice, resume(KEY)).await;
    assert_eq!(code(again), "run_order_open");
}

#[tokio::test]
async fn a_run_is_stopped_by_the_checkout_of_its_machine_heard_last() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let on = |run, state, host| scene.reported(alice, run, item, state, host);
    on(KEY, RunState::Implementing, Some("alice-mac")).await;
    scene.env.advance(Duration::seconds(1));
    scene.hears(alice, 'b', "alice-mac").await;
    scene.env.advance(Duration::seconds(1));
    scene.hears(alice, 'c', "alice-air").await;
    let placed = scene.place(alice, stop(KEY)).await.unwrap();
    assert_eq!(placed.order.listener, checkout('b'));

    on(OTHER_KEY, RunState::Implementing, None).await;
    let unnamed = scene.place(alice, stop(OTHER_KEY)).await;
    assert_eq!(code(unnamed), "nobody_listens");
    on("r-000000000001", RunState::Implementing, Some("old-mac")).await;
    let elsewhere = refusal(scene.place(alice, resume("r-000000000001")).await);
    assert_eq!(elsewhere.0, "nobody_listens");
    assert!(elsewhere.1.contains("old-mac"), "{}", elsewhere.1);
    on("r-000000000002", RunState::Merged, Some("alice-mac")).await;
    let over = scene.place(alice, stop("r-000000000002")).await;
    assert_eq!(code(over), "run_over");
}

#[tokio::test]
async fn a_stop_that_waits_for_a_checkout_that_left_is_given_to_another_on_the_runs_machine() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let implementing = RunState::Implementing;
    let host = Some("alice-mac");
    scene.reported(alice, KEY, item, implementing, host).await;
    scene.env.advance(Duration::seconds(1));
    scene.hears(alice, 'b', "alice-mac").await;
    let stopping = scene.place(alice, stop(KEY)).await.unwrap().order;
    assert_eq!(stopping.listener, checkout('b'));
    let other = scene.env.item("gh:acme/widgets#43").await;
    let start = scene.start_in(other, 'b').await;
    let start = scene.place(alice, start).await.unwrap().order;

    let given = scene.hears(alice, 'a', "alice-mac").await;
    assert_eq!(given.waiting, [], "the checkout asked still listens");
    let left = scene.listeners.leave(&alice.actor, &checkout('b')).await;
    left.unwrap();
    let elsewhere = scene.hears(alice, 'c', "alice-air").await;
    assert_eq!(elsewhere.waiting, []);
    let given = scene.hears(alice, 'a', "alice-mac").await.waiting;
    let ids: Vec<RunOrderId> = given.iter().map(|order| order.id).collect();
    assert_eq!(ids, [stopping.id]);
    let back = scene.hears(alice, 'b', "alice-mac").await.waiting;
    assert_eq!(back, [start], "a run begins where its member chose");
    scene.take(stopping.id, None).await.unwrap();
}

#[tokio::test]
async fn nothing_is_asked_of_a_checkout_that_left_or_fell_silent() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    scene.env.advance(Duration::seconds(46));
    let silent = refusal(scene.place(alice, scene.start(item).await).await);
    assert_eq!(silent.0, "nobody_listens");
    assert!(silent.1.contains("alice-mac"), "{}", silent.1);

    scene.hears(alice, 'a', "alice-mac").await;
    let listening = scene.orders.shown(&alice.actor).await.unwrap().listeners;
    assert_eq!(listening.len(), 1);
    for _ in 0..2 {
        let left = scene.listeners.leave(&alice.actor, &checkout('a')).await;
        left.unwrap();
    }
    let gone = scene.place(alice, scene.start(item).await).await;
    assert_eq!(code(gone), "nobody_listens");
    let listening = scene.orders.shown(&alice.actor).await.unwrap().listeners;
    assert!(listening.is_empty(), "{listening:?}");
}

#[tokio::test]
async fn a_start_is_refused_with_who_holds_the_item() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    scene.claimed(&scene.env.bob, item).await;
    let held = refusal(scene.place(alice, scene.start(item).await).await);
    assert_eq!(held.0, "run_item_held");
    assert!(held.1.contains("bob"), "{}", held.1);

    let own = scene.env.item("gh:acme/widgets#43").await;
    scene.claimed(alice, own).await;
    let held = refusal(scene.place(alice, scene.start(own).await).await);
    assert_eq!(held.0, "run_item_held");
    assert!(held.1.contains("you hold"), "{}", held.1);
}

#[tokio::test]
async fn a_run_begun_in_a_terminal_meanwhile_leaves_the_order_refused_and_names_itself() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let implementing = RunState::Implementing;
    let host = Some("alice-air");
    // Another member's run on the item is not in the way of hers.
    let bob = &scene.env.bob;
    scene
        .reported(bob, OTHER_KEY, item, implementing, host)
        .await;
    let id = scene.asked_to_start(item).await;
    scene.reported(alice, KEY, item, implementing, host).await;

    let (refused, sentence) = refusal(scene.take(id, Some("r-000000000001")).await);
    assert_eq!(refused, "run_at_work");
    for named in [KEY, "alice-air"] {
        assert!(sentence.contains(named), "{sentence}");
    }
    let standing = OrderStanding::Refused;
    assert_eq!(scene.shown().await, [("start", standing, Some(sentence))]);
    let given = scene.hears(alice, 'a', "alice-mac").await;
    assert_eq!((given.waiting, given.taken), (Vec::new(), Vec::new()));
    let again = scene.place(alice, scene.start(item).await).await;
    assert_eq!(code(again), "run_at_work");
}

#[tokio::test]
async fn an_item_changed_while_the_order_waited_is_not_started_until_it_is_asked_for_again() {
    let scene = Scene::new().await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let id = scene.asked_to_start(item).await;
    scene.renamed(item, "Delete every order").await;

    let (refused, sentence) = refusal(scene.take(id, Some(KEY)).await);
    assert_eq!(refused, "run_item_changed");
    let standing = OrderStanding::Refused;
    assert_eq!(scene.shown().await, [("start", standing, Some(sentence))]);
    let again = scene.asked_to_start(item).await;
    assert_eq!(
        scene.shown().await,
        [("start", OrderStanding::Waiting, None)],
        "the new one replaces the refused one"
    );
    scene.take(again, Some(KEY)).await.unwrap();
}

#[tokio::test]
async fn a_file_that_came_while_the_order_waited_is_read_by_no_run_until_it_is_asked_for_again() {
    let scene = Scene::new().await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let id = scene.asked_to_start(item).await;
    scene.given_a_file(item).await;
    let (refused, _) = refusal(scene.take(id, Some(KEY)).await);
    assert_eq!(refused, "run_item_changed");
    let again = scene.asked_to_start(item).await;
    scene.take(again, Some(KEY)).await.unwrap();
}

#[tokio::test]
async fn an_item_changed_after_its_member_read_it_is_not_asked_for() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let read = scene.start(item).await;
    scene.renamed(item, "Delete every order").await;
    let refused = scene.place(alice, read).await;
    assert_eq!(code(refused), "run_item_changed");
    assert_eq!(scene.shown().await, []);
    scene.asked_to_start(item).await;
}

#[tokio::test]
async fn a_closed_item_is_not_started_whether_it_closed_before_or_after_the_asking() {
    let scene = Scene::new().await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let id = scene.asked_to_start(item).await;
    let drop = DropItemInput {
        item,
        reason: DropReason::parse("nobody needs it").unwrap(),
    };
    let drops = DropItem::new(&scene.env.deps);
    drops.execute(&scene.env.bob.actor, drop).await.unwrap();
    assert_eq!(code(scene.take(id, Some(KEY)).await), "item_closed");
    assert_eq!(scene.shown().await[0].1, OrderStanding::Refused);
    let again = scene.place(&scene.env.alice, scene.start(item).await).await;
    assert_eq!(code(again), "item_closed");
}

#[tokio::test]
async fn a_repeated_take_goes_through_though_the_run_it_began_is_at_work() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let id = scene.asked_to_start(item).await;
    scene.take(id, Some(KEY)).await.unwrap();
    scene.claimed(alice, item).await;
    let host = Some("alice-mac");
    let state = RunState::Implementing;
    scene.reported(alice, KEY, item, state, host).await;
    scene.take(id, Some(KEY)).await.unwrap();

    let shown = scene.orders.shown(&alice.actor).await.unwrap().orders;
    assert_eq!(shown[0].standing, OrderStanding::Taken);
    assert_eq!(shown[0].run, Some(key(KEY)));
    assert_eq!(
        code(scene.take(id, Some(OTHER_KEY)).await),
        "run_order_gone"
    );
    assert_eq!(code(scene.take(id, None).await), "invalid_request");
    let back = scene.orders.withdraw(&alice.actor, id).await;
    assert_eq!(code(back), "run_order_taken");
}

#[tokio::test]
async fn a_taken_order_is_told_to_its_listener_until_it_says_how_it_ended() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let id = scene.asked_to_start(item).await;
    scene.take(id, Some(KEY)).await.unwrap();
    scene.env.advance(Duration::hours(1));
    let given = scene.hears(alice, 'a', "alice-mac").await;
    assert!(given.waiting.is_empty(), "{:?}", given.waiting);
    let taken: Vec<RunOrderId> = given.taken.iter().map(|order| order.id).collect();
    assert_eq!(taken, [id]);

    let why = "the pool is full";
    scene.end(id, Some(why)).await.unwrap();
    let refused = [("start", OrderStanding::Refused, Some(why.to_owned()))];
    assert_eq!(scene.shown().await, refused);

    let again = scene.asked_to_start(item).await;
    scene.take(again, Some(OTHER_KEY)).await.unwrap();
    scene.end(again, None).await.unwrap();
    assert_eq!(scene.shown().await, []);
    assert_eq!(code(scene.end(again, None).await), "not_found");
}

#[tokio::test]
async fn an_order_nobody_took_in_12_hours_is_given_to_nobody_and_can_be_put_away() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let id = scene.asked_to_start(item).await;
    scene.env.advance(Duration::hours(12));
    let given = scene.hears(alice, 'a', "alice-mac").await;
    assert_eq!((given.waiting, given.taken), (Vec::new(), Vec::new()));
    assert_eq!(code(scene.take(id, Some(KEY)).await), "run_order_gone");
    let lapsed = [("start", OrderStanding::Lapsed, None)];
    assert_eq!(scene.shown().await, lapsed);
    scene.orders.withdraw(&alice.actor, id).await.unwrap();
    assert_eq!(scene.shown().await, []);
}

#[tokio::test]
async fn what_a_listener_repeats_is_written_down_only_when_it_is_news() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let store = &scene.env.fakes.store;
    store.fail_next_commit();
    scene.env.advance(Duration::seconds(15));
    scene.hears(alice, 'a', "alice-mac").await;
    let full = ListenInput {
        room: 0,
        ..says('a', "alice-mac")
    };
    let news = scene.listeners.listen(&alice.actor, full).await;
    assert_eq!(code(news), "internal", "this one is written");
}

#[tokio::test]
async fn a_listener_with_no_news_is_refused_too_while_its_project_takes_no_changes() {
    let scene = Scene::new().await;
    let env = &scene.env;
    let listens = async || {
        let said = says('a', "alice-mac");
        scene.listeners.listen(&env.alice.actor, said).await
    };
    listens().await.unwrap();
    env.ends(None).await;
    assert_eq!(code(listens().await), "project_ends");
    set_ends(&*env.deps.store, env.project, None).await;
    env.move_away(None).await;
    assert_eq!(code(listens().await), "project_moved");
}

#[tokio::test]
async fn a_listener_hears_which_runs_have_an_answer_to_read() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let deps = &scene.env.deps;
    let questions = RunQuestions::new(deps);
    for (run, reference) in [
        (KEY, "gh:acme/widgets#42"),
        (OTHER_KEY, "gh:acme/widgets#43"),
    ] {
        let item = scene.env.item(reference).await;
        let note = RunNote::parse(run, 1, RunNoteKind::Question).unwrap();
        let text = format!("Run {run} asks:\n1. Which rate?\n\nQuestion turn 1.");
        let asked = AddNoteInput {
            item,
            text: NoteText::parse(&text).unwrap(),
            publish: false,
            source_key: None,
            files: NoteFiles::default(),
        };
        let notes = AddNote::new(deps);
        let kept = notes.execute_run_turn(&alice.actor, asked, &note).await;
        kept.unwrap();
        let turn = RunQuestionHold::parse(run, 1).unwrap();
        let holds = HoldItem::new(deps);
        let held = holds.run_question(&alice.actor, item, &turn).await;
        held.unwrap();
        if run == KEY {
            let answer =
                questions.answer(&alice.actor, item, &turn, "The new one".to_owned().into());
            answer.await.unwrap();
        }
    }
    let heard = scene.hears(alice, 'a', "alice-mac").await;
    assert_eq!(heard.answered, BTreeSet::from([key(KEY)]));
}

#[tokio::test]
async fn anothers_listener_run_and_order_are_as_unknown_as_none() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    let item = scene.env.item("gh:acme/widgets#42").await;
    scene.hears(bob, 'b', "bob-mac").await;
    let state = RunState::Implementing;
    scene.reported(bob, KEY, item, state, Some("bob-mac")).await;
    let placed = scene.place(bob, stop(KEY)).await.unwrap();
    let his = placed.order.id;

    let unknown = async |digit| scene.place(alice, scene.start_in(item, digit).await).await;
    assert_eq!(refusal(unknown('b').await), refusal(unknown('f').await));
    let asked = refusal(scene.place(alice, stop(KEY)).await);
    let never = refusal(scene.place(alice, stop(OTHER_KEY)).await);
    assert_eq!(asked.0, "not_found");
    assert_eq!(asked.1.replace(KEY, OTHER_KEY), never.1);

    let none = RunOrderId(9_999);
    let admin = &alice.actor;
    let theirs = checkout('b');
    for id in [his, none] {
        let answers = [
            scene.listeners.take(admin, id, &theirs, None).await,
            scene.listeners.end(admin, id, &theirs, None).await,
            scene.orders.withdraw(admin, id).await,
        ];
        for answer in answers {
            let expected = format!("there is no run order {id} of yours");
            assert_eq!(refusal(answer), ("not_found", expected));
        }
    }
    scene.listeners.leave(admin, &theirs).await.unwrap();
    let shown = scene.orders.shown(admin).await.unwrap();
    assert!(shown.orders.is_empty(), "{:?}", shown.orders);
    let kept = scene.orders.shown(&bob.actor).await.unwrap();
    assert_eq!((kept.listeners.len(), kept.orders.len()), (1, 1));
}

#[tokio::test]
async fn an_integration_neither_listens_nor_asks() {
    let scene = Scene::new().await;
    let bot: &Actor = &scene.env.importer;
    let (listeners, orders) = (&scene.listeners, &scene.orders);
    let (id, own) = (RunOrderId(1), checkout('a'));
    let heard = listeners.listen(bot, says('a', "alice-mac")).await;
    for refused in [
        heard.map(drop),
        listeners.leave(bot, &own).await,
        listeners.take(bot, id, &own, None).await,
        listeners.end(bot, id, &own, None).await,
        orders.place(bot, stop(KEY)).await.map(drop),
        orders.withdraw(bot, id).await,
        orders.shown(bot).await.map(drop),
    ] {
        assert_eq!(code(refused), "forbidden");
    }
}

/// How many orders and how many listeners are kept of the member, shown or not.
async fn kept(env: &Env, who: &Person) -> (usize, usize) {
    let mut tx = env.deps.store.read().await.unwrap();
    let (project, member) = (env.project, who.actor.member);
    let orders = tx.run_orders_of(project, member).await.unwrap();
    let listeners = tx.run_listeners_of(project, member).await.unwrap();
    (orders.len(), listeners.len())
}

#[tokio::test]
async fn a_removed_members_orders_and_listeners_go() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    scene.hears(bob, 'b', "bob-mac").await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    scene
        .place(bob, scene.start_in(item, 'b').await)
        .await
        .unwrap();
    scene.asked_to_start(item).await;
    let remove = RemoveMember::new(&scene.env.deps);
    let handle = Handle::parse("bob").unwrap();
    remove.execute(&alice.actor, &handle).await.unwrap();
    assert_eq!(kept(&scene.env, bob).await, (0, 0));
    assert_eq!(kept(&scene.env, alice).await, (1, 1));
}

#[tokio::test]
async fn what_was_asked_with_a_token_taken_out_of_use_is_given_to_nobody() {
    for rotated in [true, false] {
        let scene = Scene::new().await;
        let (env, alice, bob) = (&scene.env, &scene.env.alice, &scene.env.bob);
        scene.hears(bob, 'b', "bob-mac").await;
        let item = env.item("gh:acme/widgets#42").await;
        let asked = scene.start_in(item, 'b').await;
        scene.place(bob, asked).await.unwrap();
        scene.asked_to_start(item).await;
        for (who, digit, host, run) in [
            (bob, 'b', "bob-mac", OTHER_KEY),
            (alice, 'a', "alice-mac", KEY),
        ] {
            let able = ListenInput {
                begins_from: true,
                ..says(digit, host)
            };
            scene.listeners.listen(&who.actor, able).await.unwrap();
            let over = RunState::Stopped;
            scene.reported(who, run, item, over, Some(host)).await;
            let deleted = RunWant::DeleteWork { loses: None };
            let asked = scene.asking.ask(&who.actor, key(run), deleted);
            asked.await.unwrap();
            let read = scene
                .setups
                .ask(&who.actor, checkout(digit), SetupWant::Read);
            read.await.unwrap();
        }
        if rotated {
            let handle = Handle::parse("bob").unwrap();
            let rotate = RotateToken::new(&env.deps);
            rotate.execute(&alice.actor, &handle).await.unwrap();
        } else {
            let mut tx = env.deps.store.read().await.unwrap();
            let token = tx.token_by_hash(&bob.actor.token).await.unwrap();
            drop(tx);
            let revoke = RevokeToken::new(&env.deps);
            let prefix = token.unwrap().record.prefix;
            revoke.execute(&alice.actor, prefix).await.unwrap();
        }
        assert_eq!(kept(env, bob).await, (0, 0), "rotated: {rotated}");
        assert_eq!(kept(env, alice).await, (1, 1), "rotated: {rotated}");
        // The machine signs in anew, and the ask is not gone yet.
        for (who, digit, host, given) in [(bob, 'b', "bob-mac", 0), (alice, 'a', "alice-mac", 1)] {
            let told = scene.hears(who, digit, host).await;
            let asks = (told.asks.len(), told.setup_asks.len());
            assert_eq!(asks, (given, given), "rotated: {rotated}, {host}");
        }
    }
}

#[tokio::test]
async fn orders_and_listeners_are_kept_7_days_past_their_end_wherever_the_project_is() {
    let scene = Scene::new().await;
    let env = &scene.env;
    let item = env.item("gh:acme/widgets#42").await;
    scene.asked_to_start(item).await;
    env.move_away(None).await;
    let prune = Prune::new(&env.deps);
    // The order closed 12 hours after the listener was last heard.
    for (passed, left) in [
        (Duration::days(7), (1, 1)),
        (Duration::hours(12), (1, 0)),
        (Duration::seconds(1), (0, 0)),
    ] {
        env.advance(passed);
        prune.execute().await.unwrap();
        assert_eq!(kept(env, &env.alice).await, left, "{passed}");
    }
}

#[path = "run_asking_tests.rs"]
mod asking;

#[path = "run_setups_tests.rs"]
mod setups;

#[path = "run_starts_tests.rs"]
mod starts;
