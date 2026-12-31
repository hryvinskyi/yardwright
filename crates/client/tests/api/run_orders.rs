//! What a machine that listens for its member hears and says: the orders it is given, how it takes
//! and ends one, and what it makes of a server older than the routes and of an order it cannot
//! read.

use std::collections::BTreeSet;

use yw_client::ClientError;
use yw_client::api::{
    EndRunOrder, GivenRunAsk, GivenRunOrder, GivenSetupAsk, ListenRequest, RunOrderWork,
    TakeRunOrder,
};
use yw_domain::area::QualifiedArea;
use yw_domain::ids::{ItemId, RunAskId, RunOrderId, SetupAskId};
use yw_domain::report::MachineId;
use yw_domain::run::ask::RunWant;
use yw_domain::run::listener::{MachineLack, RestingRuns, RunMachine};
use yw_domain::run::order::ItemDigest;
use yw_domain::run::output::{OutputNumber, OutputPlace, WantedOutput};
use yw_domain::run::pipeline::AnswerOnly;
use yw_domain::run::setup::{SealedText, SetupWant};
use yw_domain::run::start_point::{OpensAs, StartsFrom};
use yw_domain::run::{RunKey, RunReason};
use yw_domain::session::CheckoutToken;

use crate::support::{World, client, run};

fn checkout() -> CheckoutToken {
    CheckoutToken::parse("0123456789abcdef0123456789abcdef").unwrap()
}

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

fn listening() -> ListenRequest {
    ListenRequest {
        machine: RunMachine {
            id: MachineId::from_bits(7),
            host: "alice-mac".parse().unwrap(),
        },
        repository: "web".parse().unwrap(),
        room: 3,
        resting: RestingRuns::new(BTreeSet::from([key("r-ba9876543210")])).unwrap(),
        lacks: BTreeSet::from([MachineLack::ForgeSignIn]),
        agents: None,
        pipelines: None,
        answer_only: AnswerOnly::default(),
        shows_setup: true,
        takes_commands: true,
        names_files: true,
        begins_from: false,
        ends_and_checks: false,
        keeps_candidates: false,
    }
}

fn takes(run: Option<&str>) -> TakeRunOrder {
    TakeRunOrder {
        listener: checkout(),
        run: run.map(key),
    }
}

fn ends(refused: Option<&str>) -> EndRunOrder {
    EndRunOrder {
        listener: checkout(),
        refused: refused.and_then(RunReason::of),
    }
}

#[test]
fn a_listener_is_given_an_order_takes_it_twice_and_ends_it_once() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let title = "Round the bill".parse().unwrap();
    let new = yw_client::api::NewItem::new(None, title);
    let item = run(alice.create_item(&new)).unwrap().item.id;
    let heard = run(alice.listen_for_runs(&checkout(), &listening())).unwrap();
    assert_eq!((heard.waiting, heard.taken), (Vec::new(), Vec::new()));
    let areas = ["web:checkout"];
    let asked = world
        .server
        .ask_to_start(&world.alice, item.0, &areas, checkout().as_str());
    let id = RunOrderId(asked.unwrap());
    let read = run(alice.item(item)).unwrap();
    let seen = read.digest.unwrap();

    run(async {
        let given = |run: Option<&str>| GivenRunOrder {
            id,
            work: RunOrderWork::Start {
                item,
                areas: BTreeSet::from([QualifiedArea::parse("web:checkout").unwrap()]),
                seen: seen.clone(),
                base: None,
                profile: None,
                pipeline: None,
                from: None,
                branch: None,
                opens: None,
                run: run.map(key),
            },
        };
        let heard = alice.listen_for_runs(&checkout(), &listening()).await;
        assert_eq!(heard.unwrap().waiting, [given(None)]);
        let made = Some("r-0123456789ab");
        for _ in 0..2 {
            alice.take_run_order(id, &takes(made)).await.unwrap();
        }
        let heard = alice.listen_for_runs(&checkout(), &listening()).await;
        assert_eq!(heard.unwrap().taken, [given(made)]);
        let other = takes(Some("r-ffffffffffff"));
        let gone = alice.take_run_order(id, &other).await.unwrap_err();
        assert!(
            matches!(&gone, ClientError::Conflict { code, .. } if code == "run_order_gone"),
            "{gone:?}"
        );

        alice.end_run_order(id, &ends(None)).await.unwrap();
        for unknown in [
            alice.end_run_order(id, &ends(Some("late"))).await,
            alice.take_run_order(id, &takes(made)).await,
        ] {
            let unknown = unknown.unwrap_err();
            assert!(
                matches!(unknown, ClientError::Refused { status: 404, .. }),
                "an order that is gone is no sign of the server's age: {unknown:?}"
            );
        }
        alice.leave_run_listener(&checkout()).await.unwrap();
    });
}

#[test]
fn a_server_that_takes_no_orders_is_older_than_this_client() {
    let url = yw_test_server::fixed_answer(
        404,
        "application/json",
        r#"{"error":{"code":"not_found","message":"There is no such route."}}"#,
    )
    .unwrap();
    let old = client(&url, "yw_token");
    let id = RunOrderId(7);
    run(async {
        for error in [
            old.listen_for_runs(&checkout(), &listening())
                .await
                .unwrap_err(),
            old.leave_run_listener(&checkout()).await.unwrap_err(),
            old.take_run_order(id, &takes(None)).await.unwrap_err(),
            old.end_run_order(id, &ends(None)).await.unwrap_err(),
        ] {
            let server = url.clone();
            assert_eq!(error, ClientError::ServerTooOld { server });
        }
    });
}

#[test]
fn what_this_client_cannot_read_of_what_is_asked_is_left_out_and_the_rest_is_given() {
    let url = yw_test_server::fixed_answer(
        200,
        "application/json",
        r#"{
            "waiting": [
                {"id": 1, "kind": "dance", "run": "r-0123456789ab"},
                {"id": 2, "kind": "start", "item": 42, "areas": ["web orders"],
                 "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                {"id": 3, "kind": "stop", "run": "r-question"},
                {"id": 4, "kind": "resume", "run": "r-0123456789ab"},
                {"id": 6, "kind": "bring_in_base", "run": "r-0123456789ab"}
            ],
            "taken": [{"id": 5, "kind": "start", "item": 42, "areas": [], "run": "r-1",
                 "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],
            "answered": [],
            "asks": [
                {"id": 7, "run": "r-question", "want": "outputs", "part": null},
                {"id": 8, "run": "r-0123456789ab", "want": "outputs",
                 "part": {"number": 1, "place": "middle"}},
                {"id": 9, "run": "r-0123456789ab", "want": "outputs",
                 "part": {"number": 1, "place": {"after": 12}}},
                {"id": 10, "run": "r-0123456789ab", "want": "dance"},
                {"id": 11, "run": "r-0123456789ab", "want": "open_tree"}
            ],
            "setup_asks": [
                {"id": 12, "want": "dance"},
                {"id": 13, "want": "read"},
                {"id": 14, "want": "sealed", "sealed": "Zm9v+"},
                {"id": 15, "want": "sealed", "sealed": "Zm9v-_"}
            ]
        }"#,
    )
    .unwrap();
    let heard = run(client(&url, "yw_token").listen_for_runs(&checkout(), &listening())).unwrap();
    let run = key("r-0123456789ab");
    let readable = [
        (4, RunOrderWork::Resume { run: run.clone() }),
        (6, RunOrderWork::BringInBase { run: run.clone() }),
    ]
    .map(|(id, work)| GivenRunOrder {
        id: RunOrderId(id),
        work,
    });
    assert_eq!((heard.waiting, heard.taken), (readable.to_vec(), vec![]));
    let part = Some(WantedOutput {
        number: OutputNumber::FIRST,
        place: OutputPlace::After(12),
    });
    let asks = [(9, RunWant::Outputs { part }), (11, RunWant::OpenTree)].map(|(id, want)| {
        let (id, run) = (RunAskId(id), run.clone());
        GivenRunAsk { id, run, want }
    });
    assert_eq!(heard.asks, asks);
    let sealed = SealedText::parse("Zm9v-_").unwrap();
    let setup_asks =
        [(13, SetupWant::Read), (15, SetupWant::Sealed { sealed })].map(|(id, want)| {
            GivenSetupAsk {
                id: SetupAskId(id),
                want,
            }
        });
    assert_eq!(heard.setup_asks, setup_asks);
}

/// What names a run by a key yw did not make, a branch as git does not or a commit by a short name, or has
/// a base beside the place it begins from, is left out.
#[test]
fn a_run_is_given_to_begin_from_elsewhere_and_to_work_at_its_pull_request() {
    let url = yw_test_server::fixed_answer(
        200,
        "application/json",
        r#"{
            "waiting": [
                {"id": 1, "kind": "start_from", "item": 42, "areas": [],
                 "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                 "from": {"run": "r-ba9876543210"}, "branch": "alice/42-round", "opens": "draft"},
                {"id": 2, "kind": "start_from", "item": 42, "areas": [], "base": "main",
                 "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                 "from": {"run": "r-ba9876543210"}},
                {"id": 3, "kind": "start_from", "item": 42, "areas": [], "branch": "refs/heads/x",
                 "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                {"id": 4, "kind": "publish", "run": "r-0123456789ab"},
                {"id": 5, "kind": "retarget", "run": "r-0123456789ab", "base": "main",
                 "moved": true},
                {"id": 6, "kind": "go_on_from", "run": "r-0123456789ab",
                 "head": "cccccccccccccccccccccccccccccccccccccccc"},
                {"id": 7, "kind": "publish", "run": "r-question"},
                {"id": 8, "kind": "retarget", "run": "r-question", "base": "main", "moved": true},
                {"id": 9, "kind": "go_on_from", "run": "r-question",
                 "head": "cccccccccccccccccccccccccccccccccccccccc"},
                {"id": 10, "kind": "go_on_from", "run": "r-0123456789ab", "head": "cccccccc"}
            ],
            "taken": [], "answered": []
        }"#,
    )
    .unwrap();
    let heard = run(client(&url, "yw_token").listen_for_runs(&checkout(), &listening())).unwrap();
    let run = key("r-0123456789ab");
    let given = [
        (
            1,
            RunOrderWork::Start {
                item: ItemId(42),
                areas: BTreeSet::new(),
                seen: ItemDigest::parse(&"a".repeat(64)).unwrap(),
                base: None,
                profile: None,
                pipeline: None,
                from: Some(StartsFrom::Run(key("r-ba9876543210"))),
                branch: Some("alice/42-round".parse().unwrap()),
                opens: Some(OpensAs::Draft),
                run: None,
            },
        ),
        (4, RunOrderWork::Publish { run: run.clone() }),
        (
            5,
            RunOrderWork::Retarget {
                run: run.clone(),
                base: "main".parse().unwrap(),
                moved: true,
            },
        ),
        (
            6,
            RunOrderWork::GoOnFrom {
                run,
                head: "c".repeat(40).parse().unwrap(),
            },
        ),
    ]
    .map(|(id, work)| GivenRunOrder {
        id: RunOrderId(id),
        work,
    });
    assert_eq!(heard.waiting, given);
}

/// A field of the request, and what makes a listener say it.
type Said = (&'static str, fn(&mut ListenRequest));

#[test]
fn a_listener_says_what_an_older_server_does_not_know_only_when_it_does_it() {
    let does: [Said; 6] = [
        ("takes_commands", |listening| {
            listening.takes_commands = true
        }),
        ("names_files", |listening| listening.names_files = true),
        ("begins_from", |listening| listening.begins_from = true),
        ("ends_and_checks", |listening| {
            listening.ends_and_checks = true;
        }),
        ("keeps_candidates", |listening| {
            listening.keeps_candidates = true;
        }),
        ("answer_only", |listening| {
            let names = ["research".parse().unwrap()].into();
            listening.answer_only = AnswerOnly::new(names).unwrap();
        }),
    ];
    for (done, change) in does {
        let mut listening = ListenRequest {
            takes_commands: false,
            names_files: false,
            ..listening()
        };
        change(&mut listening);
        let said = serde_json::to_value(listening).unwrap();
        for (what, _) in does {
            let is_said = said.get(what).is_some();
            assert_eq!(is_said, what == done, "{what} of one that does {done}");
        }
    }
}
