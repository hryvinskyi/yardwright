//! Runs that begin from elsewhere than their base, and what is asked of a run at its pull request:
//! which claim lets one begin, who may ask, and that only a checkout whose `yw` can do it is asked, is
//! given it and takes it.

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::KeptRun;
use yw_domain::run::start_point::{Agreed, Began, BeganFrom, FromPull, PullWay, StartsFrom};
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::*;
use crate::ports::{ForgePull, SeenPull};

fn pull(text: &str) -> PrRef {
    PrRef::parse(text).unwrap()
}

fn head() -> CommitSha {
    CommitSha::parse(&"c".repeat(40)).unwrap()
}

/// What the checkout `a` of `repository` on alice-mac says, whose `yw` can begin a run from elsewhere
/// than its base or cannot.
fn says_of(repository: &str, begins_from: bool) -> ListenInput {
    ListenInput {
        repository: RepoId::parse(repository).unwrap(),
        begins_from,
        ends_and_checks: false,
        version: None,
        ..says('a', "alice-mac")
    }
}

fn publish(run: &str) -> RunOrderAsk {
    RunOrderAsk::Publish { run: key(run) }
}

/// What is asked of a run at its pull request and only of a `yw` that knows it.
fn at_its_pull(run: &str) -> [RunOrderAsk; 3] {
    [
        publish(run),
        RunOrderAsk::Retarget {
            run: key(run),
            base: BranchName::parse("release").unwrap(),
            moved: false,
        },
        RunOrderAsk::GoOnFrom {
            run: key(run),
            head: head(),
        },
    ]
}

impl Scene {
    async fn says(&self, said: ListenInput) -> ListenerOrders {
        let alice = &self.env.alice.actor;
        self.listeners.listen(alice, said).await.unwrap()
    }

    /// Alice's claim on the item is in review with the pull request.
    async fn in_review(&self, item: ItemId, pr: &str) {
        self.claimed(&self.env.alice, item).await;
        let review = StartReviewInput {
            item,
            pr: pull(pr),
            more: false,
            head: None,
        };
        let reviews = StartReview::new(&self.env.deps);
        let started = reviews.execute(&self.env.alice.actor, review).await;
        started.unwrap();
    }

    /// Alice's run [`KEY`] of the item came to `state` on alice-mac, its work shown in the pull request.
    async fn published(&self, item: ItemId, state: RunState, pr: &str) {
        let story = Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap();
        let report = RunReport {
            story: Some(PublishedStory {
                story,
                pull: pull(pr),
                shared: false,
            }),
            ..report(item, state, Some("alice-mac"))
        };
        let runs = ReportedRuns::new(&self.env.deps);
        let alice = &self.env.alice.actor;
        runs.report(alice, key(KEY), report).await.unwrap();
    }

    /// A run of the item from the pull request of this name.
    async fn start_from(&self, item: ItemId, named: &str, way: PullWay) -> RunOrderAsk {
        let mut ask = self.start(item).await;
        if let RunOrderAsk::Start { from, .. } = &mut ask {
            *from = Some(StartsFrom::Pull(FromPull {
                pr: pull(named),
                head: head(),
                way,
                agreed: Agreed::default(),
            }));
        }
        ask
    }
}

#[tokio::test]
async fn a_run_goes_on_in_the_pull_request_of_the_members_own_claim_and_in_no_other_of_its_number()
{
    let told = |words| Err(("run_item_held", words));
    for (named, way, answer) in [
        ("acme/widgets#12", PullWay::GoOn, Ok(())),
        ("acme/api#12", PullWay::GoOn, told("release it first")),
        (
            "acme/widgets#12",
            PullWay::Beside,
            told("have the run go on in that pull request"),
        ),
    ] {
        let scene = Scene::new().await;
        // The name of the pull request says which it is, and not the checkout the run is to work in.
        scene.says(says_of("api", true)).await;
        let item = scene.env.item("gh:acme/widgets#42").await;
        scene.in_review(item, "acme/widgets#12").await;
        let ask = scene.start_from(item, named, way).await;
        let what = format!("{way:?} of {named}");
        match (scene.place(&scene.env.alice, ask).await, answer) {
            (Ok(placed), Ok(())) => {
                let given = scene.says(says_of("api", true)).await.waiting;
                assert_eq!(given, std::slice::from_ref(&placed.order), "{what}");
                let taken = scene.take(placed.order.id, Some(KEY)).await;
                taken.unwrap_or_else(|refused| panic!("{what}: {refused}"));
            }
            (Err(refused), Err((code, words))) => {
                assert_eq!(refused.code(), code, "{what}");
                assert!(refused.to_string().contains(words), "{what}: {refused}");
            }
            (answer, _) => panic!("{what}: {answer:?}"),
        }
    }
}

#[tokio::test]
async fn a_run_goes_on_in_no_pull_request_that_another_of_the_member_is_in() {
    let (here, elsewhere) = ("gh:acme/widgets#42", "gh:acme/widgets#43");
    let waits = (RunState::WaitingForPerson, "run_waits_there");
    let works = (RunState::Implementing, "run_at_work");
    for (is_claimed, worked_on, (state, refused)) in [
        (true, here, waits),
        (false, here, waits),
        (false, elsewhere, waits),
        (false, elsewhere, works),
    ] {
        let scene = Scene::new().await;
        scene.says(says_of("default", true)).await;
        let alice = &scene.env.alice;
        let item = scene.env.item(here).await;
        if is_claimed {
            scene.in_review(item, "acme/widgets#12").await;
        }
        let its_item = if worked_on == here {
            item
        } else {
            scene.env.item(worked_on).await
        };
        scene.published(its_item, state, "acme/widgets#12").await;
        let start = scene
            .start_from(item, "acme/widgets#12", PullWay::GoOn)
            .await;
        let (code, said) = refusal(scene.place(alice, start).await);
        assert_eq!(code, refused, "{state} on {worked_on}: {said}");
        for named in [KEY, "alice-mac", "acme/widgets#12"] {
            assert!(said.contains(named), "{said}");
        }
    }
}

#[tokio::test]
async fn a_silent_run_is_in_its_pull_request_while_its_member_holds_its_item() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    let item = scene.env.item("gh:acme/widgets#42").await;
    let start = async || {
        scene.says(says_of("default", true)).await;
        let ask = scene
            .start_from(item, "acme/widgets#12", PullWay::GoOn)
            .await;
        scene.place(alice, ask).await
    };
    let silent = KeptRun::HEARD + Duration::seconds(1);
    let state = RunState::Implementing;

    let hers = scene.env.item("gh:acme/widgets#43").await;
    scene.published(hers, state, "acme/widgets#12").await;
    scene.claimed(alice, hers).await;
    scene.env.advance(silent);
    assert_eq!(code(start().await), "run_at_work");

    let release = Release::new(&scene.env.deps);
    release.execute(&alice.actor, hers).await.unwrap();
    scene.claimed(bob, hers).await;
    start().await.unwrap();
}

#[tokio::test]
async fn a_second_start_in_one_pull_request_waits_until_the_first_is_carried_out() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    scene.says(says_of("default", true)).await;
    let first = scene.env.item("gh:acme/widgets#42").await;
    let second = scene.env.item("gh:acme/widgets#43").await;
    let start = async |item| {
        let ask = scene
            .start_from(item, "acme/widgets#12", PullWay::GoOn)
            .await;
        scene.place(alice, ask).await
    };
    let placed = start(first).await.unwrap();
    scene.take(placed.order.id, Some(KEY)).await.unwrap();
    let (code, said) = refusal(start(second).await);
    assert_eq!(code, "run_order_open", "{said}");
    for named in ["alice-mac", "acme/widgets#12"] {
        assert!(said.contains(named), "{said}");
    }
    scene.end(placed.order.id, None).await.unwrap();
    start(second).await.unwrap();
}

#[tokio::test]
async fn a_start_in_a_pull_request_is_told_that_its_checkout_listens_no_more() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    scene.in_review(item, "acme/widgets#12").await;
    let start = scene
        .start_from(item, "acme/widgets#12", PullWay::GoOn)
        .await;
    let checkout = checkout('a');
    let left = scene.listeners.leave(&alice.actor, &checkout);
    left.await.unwrap();
    assert_eq!(code(scene.place(alice, start).await), "nobody_listens");
}

#[tokio::test]
async fn a_run_begins_from_the_work_of_no_run_but_one_of_the_same_member() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    scene.says(says_of("default", true)).await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let over = RunState::Stopped;
    scene.reported(alice, KEY, item, over, None).await;
    scene.reported(bob, OTHER_KEY, item, over, None).await;
    let start = async |run: &str| {
        let mut ask = scene.start(item).await;
        if let RunOrderAsk::Start { from, .. } = &mut ask {
            *from = Some(StartsFrom::Run(key(run)));
        }
        scene.place(alice, ask).await
    };
    for not_hers in [OTHER_KEY, "r-000000000001"] {
        assert_eq!(code(start(not_hers).await), "not_found", "{not_hers}");
    }
    start(KEY).await.unwrap();
}

#[tokio::test]
async fn an_older_yw_is_asked_for_nothing_it_does_not_know_and_is_named() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let waits = RunState::WaitingForPerson;
    let host = Some("alice-mac");
    scene.reported(alice, KEY, item, waits, host).await;
    let other = scene.env.item("gh:acme/widgets#43").await;
    let start = scene
        .start_from(other, "acme/widgets#12", PullWay::Beside)
        .await;
    let named = |(code, said): (&str, String)| {
        assert_eq!(code, "starts_unsupported");
        assert!(said.contains("alice-mac"), "{said}");
    };
    for ask in std::iter::once(start).chain(at_its_pull(KEY)) {
        named(refusal(scene.place(alice, ask).await));
    }
    named(refusal(scene.asks_run(alice, RunWant::Conflicts).await));
    assert_eq!(scene.shown().await, []);
    let lists = SetupWant::Starts { search: None };
    let asks = async || {
        scene
            .setups
            .ask(&alice.actor, checkout('a'), lists.clone())
            .await
    };
    named(refusal(asks().await));

    let newer = ListenInput {
        shows_setup: false,
        ..says_of("web", true)
    };
    scene.says(newer).await;
    asks().await.unwrap();
    scene.asks_run(alice, RunWant::Conflicts).await.unwrap();
}

#[tokio::test]
async fn an_order_accepted_for_a_newer_yw_waits_for_one_and_its_member_reads_why() {
    let scene = Scene::new().await;
    let alice = &scene.env.alice;
    scene.says(says_of("web", true)).await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let ask = scene
        .start_from(item, "acme/widgets#12", PullWay::Beside)
        .await;
    let order = scene.place(alice, ask).await.unwrap().order;
    let held_up = async || {
        let shown = scene.orders.shown(&alice.actor).await.unwrap().orders;
        let [shown] = &shown[..] else {
            panic!("one order: {shown:?}")
        };
        assert_eq!(shown.standing, OrderStanding::Waiting);
        shown.held_up.as_ref().map(ToString::to_string)
    };
    assert_eq!(held_up().await, None);

    assert_eq!(scene.says(says_of("web", false)).await.waiting, []);
    let (refused, sentence) = refusal(scene.take(order.id, Some(KEY)).await);
    assert_eq!(refused, "starts_unsupported");
    assert!(sentence.contains("alice-mac"), "{sentence}");
    assert_eq!(held_up().await, Some(sentence));
    scene
        .listeners
        .leave(&alice.actor, &checkout('a'))
        .await
        .unwrap();
    assert_eq!(held_up().await, None, "nobody listens");
    let gone = scene.take(order.id, Some(KEY)).await;
    assert_eq!(code(gone), "nobody_listens");

    let given = scene.says(says_of("web", true)).await.waiting;
    assert_eq!(given, std::slice::from_ref(&order));
    scene.take(order.id, Some(KEY)).await.unwrap();
}

#[tokio::test]
async fn a_run_works_at_its_pull_request_for_its_own_member_while_that_waits_for_them() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice, &scene.env.bob);
    scene.says(says_of("web", true)).await;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let host = Some("alice-mac");
    for (run, state, code) in [
        (KEY, RunState::WaitingForPerson, None),
        (OTHER_KEY, RunState::WaitingForCi, Some("run_not_waiting")),
        ("r-000000000001", RunState::Merged, Some("run_over")),
    ] {
        scene.reported(alice, run, item, state, host).await;
        for ask in at_its_pull(run) {
            let theirs = refusal(scene.place(bob, ask.clone()).await);
            assert_eq!(theirs.0, "not_found", "{ask:?}");
            match (scene.place(alice, ask.clone()).await, code) {
                (Ok(placed), None) => {
                    assert_eq!(placed.run, Some(key(run)));
                    let given = scene.says(says_of("web", true)).await.waiting;
                    assert_eq!(given, std::slice::from_ref(&placed.order), "{ask:?}");
                    let withdrawn = scene.orders.withdraw(&alice.actor, placed.order.id);
                    withdrawn.await.unwrap();
                }
                (Err(refused), Some(code)) => assert_eq!(refused.code(), code, "{ask:?}"),
                (answer, _) => panic!("{answer:?} to {ask:?} while {state}"),
            }
        }
    }
}

/// How the forge is known to have shown pull request 7: open, as it changed last at this instant.
type ReadOpen = Option<OffsetDateTime>;

#[tokio::test]
async fn the_work_of_a_run_that_went_on_in_an_open_pull_request_stays_though_no_claim_has_it() {
    let scene = Scene::new().await;
    scene.says(says_of("web", true)).await;
    let alice = &scene.env.alice;
    let item = scene.env.item("gh:acme/widgets#42").await;
    let went_on = Began {
        from: Some(BeganFrom::Pull {
            pr: pull("acme/widgets#7"),
            way: PullWay::GoOn,
        }),
        ..Began::default()
    };
    let stopped = RunReport {
        began: Some(went_on),
        ..report(item, RunState::Stopped, Some("alice-mac"))
    };
    let runs = ReportedRuns::new(&scene.env.deps);
    runs.report(&alice.actor, key(KEY), stopped).await.unwrap();
    let mut tx = scene.env.deps.store.begin().await.unwrap();
    let seen = open_pull(7, OffsetDateTime::UNIX_EPOCH);
    tx.put_forge_pull(scene.env.project, &seen).await.unwrap();
    tx.commit().await.unwrap();

    let asked = scene.asks_run(alice, RunWant::DeleteWork { loses: None });
    let (code, said) = refusal(asked.await);
    assert_eq!(code, "run_pull_open");
    assert!(said.contains("acme/widgets#7"), "{said}");
}

#[tokio::test]
async fn the_work_of_a_run_is_deleted_only_once_the_run_is_over_and_its_pull_request_is_not_open() {
    let after = OffsetDateTime::UNIX_EPOCH + Duration::minutes(1);
    for (what, state, recorded, read_open, answer) in [
        (
            "it goes on",
            RunState::WaitingForPerson,
            false,
            None,
            Err("run_not_over"),
        ),
        (
            "it is over",
            RunState::Rejected,
            false,
            None as ReadOpen,
            Ok(()),
        ),
        (
            "a claim has its pull request in review",
            RunState::Rejected,
            true,
            None,
            Err("run_pull_open"),
        ),
        (
            "the forge shows its pull request open again",
            RunState::Rejected,
            false,
            Some(after),
            Err("run_pull_open"),
        ),
    ] {
        let scene = Scene::new().await;
        scene.says(says_of("web", true)).await;
        let alice = &scene.env.alice;
        let item = scene.env.item("gh:acme/widgets#42").await;
        scene.published(item, state, "acme/widgets#7").await;
        if recorded {
            scene.in_review(item, "acme/widgets#7").await;
        }
        if let Some(changed_at) = read_open {
            let mut tx = scene.env.deps.store.begin().await.unwrap();
            let seen = open_pull(7, changed_at);
            tx.put_forge_pull(scene.env.project, &seen).await.unwrap();
            tx.commit().await.unwrap();
        }
        let asked = scene.asks_run(alice, RunWant::DeleteWork { loses: None });
        let asked = asked.await.map(drop).map_err(|refused| refused.code());
        assert_eq!(asked, answer, "{what}");
    }
}

/// A pull request of acme/widgets that the forge shows open and that last changed at `updated_at`.
fn open_pull(number: u64, updated_at: OffsetDateTime) -> SeenPull {
    let repo = TrackerRepo::parse("acme/widgets").unwrap();
    SeenPull {
        pull: ForgePull {
            repo: repo.clone(),
            number: IssueNumber::new(number).unwrap(),
            title: None,
            end: None,
            draft: false,
            merged_at: None,
            updated_at,
            author: None,
            head_ref: "alice/42".to_owned(),
            head_sha: head(),
            head_repo: Some(repo),
            base_ref: "main".to_owned(),
        },
        etag: None,
        reported: None,
        mergeable_told: None,
        recorded: false,
    }
}
