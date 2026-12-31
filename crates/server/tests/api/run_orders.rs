//! What a member asks of their own machine from the browser (`/ui/api/run-control`,
//! `/ui/api/run-orders`) and how the machine hears of it and answers (`/v1/run-listeners`,
//! `/v1/run-orders`): an order goes from the browser to the checkout it is for and what became of
//! it comes back, nobody but its member meets it, and a field that breaks a rule is named.

use axum::http::{Method, StatusCode, header};
use semver::Version;
use serde_json::{Value, json};

use yw_domain::member::Role;
use yw_server::http::HttpOptions;
use yw_server::ui::LANGUAGE_HEADER;
use yw_server::versions::ClientVersions;

use crate::support::{Answer, PEER, Person, World, assert_error, request};
use crate::ui_support::{Browser, sign_in};

const CONTROL: &str = "/ui/api/run-control";
const ORDERS: &str = "/ui/api/run-orders";

const CHECKOUT: &str = "0123456789abcdef0123456789abcdef";
const OTHER_CHECKOUT: &str = "fedcba9876543210fedcba9876543210";
const MACHINE: &str = "00000000000000000000000000000a11";
const RUN: &str = "r-0123456789ab";
const RESTING: &str = "r-ba9876543210";

/// The admin carol, and the members alice and bob, alice with a browser, in a project with the
/// area `web:orders`.
struct Desk {
    world: World,
    carol: Person,
    alice: Person,
    bob: Person,
    browser: Browser,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let carol = world.project("acme", "carol").await;
        let alice = world.member(&carol, "alice", Role::Member).await;
        let bob = world.member(&carol, "bob", Role::Member).await;
        let web = json!({
            "id": "web",
            "remote": "https://github.com/acme/widgets",
            "areas": [{"name": "orders", "paths": ["src/orders/**"]}]
        });
        world.settings(&carol, json!({ "repos": [web] })).await;
        let browser = sign_in(&world, &alice).await;
        Self {
            world,
            carol,
            alice,
            bob,
            browser,
        }
    }

    /// What alice's machine is told when it says that it listens.
    async fn listens(&self) -> Value {
        let path = format!("/v1/run-listeners/{CHECKOUT}");
        let told = self.world.put(&self.alice, &path, listening()).await;
        assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        told.body
    }

    /// What alice's machine says of an order: that it takes it, or how it ended.
    async fn says(&self, id: &Value, what: &str, body: Value) -> Answer {
        let path = format!("/v1/run-orders/{id}/{what}");
        self.world.post(&self.alice, &path, body).await
    }

    async fn asks(&self, body: Value) -> Answer {
        let browser = &self.browser;
        browser
            .script(&self.world, Method::POST, ORDERS, Some(body))
            .await
    }

    /// A run of the item, as alice's browser reads it now.
    async fn start(&self, item: u64) -> Value {
        let path = format!("/ui/api/kanban/items/{item}");
        let read = self.browser.script(&self.world, Method::GET, &path, None);
        let read = read.await.body;
        start(item, read["digest"].as_str().unwrap())
    }

    /// What `browser` reads of its member's machines and orders.
    async fn control(&self, browser: &Browser) -> Value {
        let read = browser
            .script(&self.world, Method::GET, CONTROL, None)
            .await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.body);
        read.body
    }

    /// What her page in Ukrainian reads of it.
    async fn control_in_ukrainian(&self) -> Value {
        let mut read = request(Method::GET, CONTROL, None, None);
        let headers = read.headers_mut();
        headers.insert(LANGUAGE_HEADER, "uk".parse().unwrap());
        headers.insert(header::COOKIE, self.browser.cookie.parse().unwrap());
        self.world.send(read, PEER).await.body
    }

    /// Alice's machine reports that her run works on the item.
    async fn works_on(&self, item: u64) {
        self.reports(item, "implementing").await;
    }

    /// Alice's machine reports that her run of the item is in `state`.
    async fn reports(&self, item: u64, state: &str) {
        let report = json!({
            "seq": 1, "items": [{"item": item}], "state": state, "round": 1,
            "machine": {"id": MACHINE, "host": "alice-mac"},
        });
        let path = format!("/v1/runs/{RUN}");
        let kept = self.world.put(&self.alice, &path, report).await;
        assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    }
}

fn listening() -> Value {
    json!({
        "machine": {"id": MACHINE, "host": "alice-mac"},
        "repository": "web", "room": 2, "resting": [RESTING], "lacks": ["forge_sign_in"],
        "agents": {
            "usual": {"ready": {
                "implementer": agent("example-1"), "reviewer": {"ready": agent("example-2")},
            }},
            "profiles": {
                "alone": {"ready": {"implementer": agent("example-1"), "reviewer": "unneeded"}},
                "quick": {"unready": "none is installed"},
                "short": {"ready": {
                    "implementer": agent("example-1"), "reviewer": {"unready": "none is installed"},
                }},
            },
        },
        "pipelines": {"plan": {"fit": "A plan first"}, "broken": "unfit"},
        "answer_only": ["plan"],
        "takes_commands": true, "names_files": true, "begins_from": true,
        "ends_and_checks": true, "keeps_candidates": true,
    })
}

fn agent(model: &str) -> Value {
    json!({"program": "Some Agent", "model": model, "effort": "high"})
}

fn start(item: u64, seen: &str) -> Value {
    json!({
        "kind": "start", "item": item, "areas": ["web:orders"], "listener": CHECKOUT, "seen": seen,
    })
}

fn done(answer: &Answer) {
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.body, json!({}));
}

#[tokio::test]
async fn a_start_asked_in_the_browser_reaches_its_checkout_and_why_it_failed_comes_back() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Round the bill").await;
    let nothing = json!({"waiting": [], "taken": [], "answered": [], "asks": [], "setup_asks": []});
    assert_eq!(desk.listens().await, nothing);

    let mut ask = desk.start(item).await;
    ask["base"] = json!("release/2");
    ask["profile"] = json!("quick");
    ask["pipeline"] = json!("broken");
    let unfit = desk.asks(ask.clone()).await;
    assert_error(&unfit, StatusCode::CONFLICT, "run_pipeline_unknown");
    ask["pipeline"] = json!("plan");
    let seen = ask["seen"].clone();
    let placed = desk.asks(ask).await;
    assert_eq!(placed.status, StatusCode::CREATED, "{}", placed.body);
    let id = placed.body["order"]["id"].clone();
    let shown = |standing: &str, run: Value, why: Value| {
        json!({
            "id": id, "kind": "start", "item": item, "run": run, "listener": CHECKOUT,
            "host": "alice-mac", "standing": standing, "why": why,
            "asked": {"base": "release/2", "profile": "quick", "pipeline": "plan"},
            "placed_at": "2026-03-02T09:00:00Z",
        })
    };
    let waits = shown("waiting", Value::Null, Value::Null);
    assert_eq!(placed.body, json!({ "order": waits }));
    let listener = json!({
        "listener": CHECKOUT, "machine": MACHINE, "host": "alice-mac", "repository": "web",
        "room": 2, "resting": [RESTING], "lacks": ["forge_sign_in"], "shows_setup": false,
        "takes_commands": true, "names_files": true, "begins_from": true,
        "ends_and_checks": true, "keeps_candidates": true, "version": null, "newer_version": null,
        "agents": [
            {
                "profile": null, "implementer": agent("example-1"),
                "reviewer": agent("example-2"), "unreviewed": null, "why": null,
            },
            {
                "profile": "alone", "implementer": agent("example-1"), "reviewer": null,
                "unreviewed": null, "why": null,
            },
            {
                "profile": "quick", "implementer": null, "reviewer": null, "unreviewed": null,
                "why": "None is installed.",
            },
            {
                "profile": "short", "implementer": agent("example-1"), "reviewer": null,
                "unreviewed": "None is installed.", "why": null,
            },
        ],
        "pipelines": [
            {
                "name": "broken", "title": null,
                "why": "Its description does not fit. yw run pipelines says why on that machine.",
                "answer_only": false,
            },
            {"name": "plan", "title": "A plan first", "why": null, "answer_only": true},
        ],
    });
    assert_eq!(
        desk.control(&desk.browser).await,
        json!({"listeners": [listener], "orders": [waits]})
    );

    assert_eq!(
        desk.control_in_ukrainian().await["listeners"][0]["pipelines"][0]["why"],
        "Його опис не підходить. Чому саме, на тій машині скаже yw run pipelines."
    );

    let mut given = json!({
        "id": id, "kind": "start", "item": item, "areas": ["web:orders"], "seen": seen,
        "base": "release/2", "profile": "quick", "pipeline": "plan",
    });
    let path = format!("/v1/items/{item}");
    let says = desk.world.get(&desk.alice, &path).await.body["digest"].clone();
    assert_eq!(says, seen, "its machine can tell whether the item changed");
    assert_eq!(desk.listens().await["waiting"], json!([given]));
    let elsewhere = json!({"listener": OTHER_CHECKOUT, "run": RUN});
    let elsewhere = desk.says(&id, "take", elsewhere).await;
    assert_error(&elsewhere, StatusCode::CONFLICT, "run_order_gone");
    done(
        &desk
            .says(&id, "take", json!({"listener": CHECKOUT, "run": RUN}))
            .await,
    );
    given["run"] = json!(RUN);
    let told = desk.listens().await;
    assert_eq!(told["waiting"], json!([]));
    assert_eq!(told["taken"], json!([given]));
    let taken = shown("taken", json!(RUN), Value::Null);
    let control = desk.control(&desk.browser).await;
    assert_eq!(control["orders"], json!([taken]));

    let full = json!({"listener": CHECKOUT, "refused": "the pool is full"});
    done(&desk.says(&id, "end", full).await);
    let refused = shown("refused", Value::Null, json!("The pool is full."));
    let control = desk.control(&desk.browser).await;
    assert_eq!(control["orders"], json!([refused]));

    let put_away = format!("{ORDERS}/{id}");
    let browser = &desk.browser;
    done(
        &browser
            .script(&desk.world, Method::DELETE, &put_away, None)
            .await,
    );
    let leaves = format!("/v1/run-listeners/{CHECKOUT}");
    done(&desk.world.delete(&desk.alice, &leaves).await);
    let left = json!({"listeners": [], "orders": []});
    assert_eq!(desk.control(&desk.browser).await, left);
}

#[tokio::test]
async fn a_machine_that_names_no_pipelines_is_shown_with_none_and_is_asked_for_none() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Round the bill").await;
    let path = format!("/v1/run-listeners/{CHECKOUT}");
    let mut says_nothing = listening();
    for unsaid in ["pipelines", "takes_commands", "names_files", "begins_from"] {
        says_nothing.as_object_mut().unwrap().remove(unsaid);
    }
    let hears = async || {
        let told = desk
            .world
            .put(&desk.alice, &path, says_nothing.clone())
            .await;
        assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        told.body
    };
    hears().await;
    let control = desk.control(&desk.browser).await;
    let shown = &control["listeners"][0];
    assert_eq!(shown["pipelines"], json!([]));
    assert_eq!(shown["takes_commands"], false, "{shown}");
    assert_eq!(shown["names_files"], false, "{shown}");
    assert_eq!(shown["begins_from"], false, "{shown}");
    let placed = desk.asks(desk.start(item).await).await;
    assert_eq!(placed.status, StatusCode::CREATED, "{}", placed.body);
    let given = hears().await["waiting"][0].clone();
    assert_eq!(given["item"], json!(item));
    assert_eq!(given.get("pipeline"), None);
}

#[tokio::test]
async fn an_older_machine_is_shown_with_its_version_and_is_not_asked_to_end() {
    let latest = Some(Version::new(0, 10, 0));
    let world = World::with_options(HttpOptions {
        versions: ClientVersions::new(None, latest).unwrap(),
        ..HttpOptions::default()
    })
    .await;
    let alice = world.project("acme", "alice").await;
    let browser = sign_in(&world, &alice).await;
    let hears = async |agent: &str, ends: bool| {
        let mut says = listening();
        if !ends {
            says.as_object_mut().unwrap().remove("ends_and_checks");
        }
        let path = format!("/v1/run-listeners/{CHECKOUT}");
        let body = Some(says.to_string());
        let mut told = request(Method::PUT, &path, Some(&alice.token), body);
        let agent = agent.parse().unwrap();
        told.headers_mut().insert(header::USER_AGENT, agent);
        let told = world.send(told, PEER).await;
        assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        let shown = browser.script(&world, Method::GET, CONTROL, None).await;
        shown.body["listeners"][0].clone()
    };
    let shown = hears("yw/0.9.0 (aarch64-apple-darwin)", false).await;
    assert_eq!(shown["version"], "0.9.0", "{shown}");
    assert_eq!(shown["newer_version"], "0.10.0", "{shown}");
    assert_eq!(shown["ends_and_checks"], false, "{shown}");
    let asks = format!("/ui/api/run-listeners/{CHECKOUT}/asks");
    let end = Some(json!({"want": "end"}));
    let refused = browser.script(&world, Method::POST, &asks, end).await;
    assert_error(&refused, StatusCode::CONFLICT, "end_unsupported");

    let shown = hears("yw/0.10.0", true).await;
    assert_eq!(shown["version"], "0.10.0", "{shown}");
    assert_eq!(shown["newer_version"], Value::Null, "{shown}");
    assert_eq!(shown["ends_and_checks"], true, "{shown}");
}

#[tokio::test]
async fn a_run_is_stopped_and_has_to_go_on_by_its_key_and_an_order_carried_out_is_gone() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Round the bill").await;
    desk.works_on(item).await;
    desk.listens().await;
    for kind in ["stop", "resume", "bring_in_base"] {
        let placed = desk.asks(json!({"kind": kind, "run": RUN})).await;
        assert_eq!(placed.status, StatusCode::CREATED, "{}", placed.body);
        let order = &placed.body["order"];
        let told = (&order["kind"], &order["item"], &order["run"]);
        assert_eq!(told, (&json!(kind), &json!(item), &json!(RUN)));
        let given = json!({"id": order["id"], "kind": kind, "run": RUN});
        assert_eq!(desk.listens().await["waiting"], json!([given]));
        for (what, body) in [
            ("take", json!({"listener": CHECKOUT, "run": null})),
            ("end", json!({"listener": CHECKOUT, "refused": null})),
        ] {
            done(&desk.says(&order["id"], what, body).await);
        }
        assert_eq!(desk.control(&desk.browser).await["orders"], json!([]));
    }
}

#[tokio::test]
async fn a_start_from_elsewhere_and_what_a_run_does_at_its_pull_request_reach_the_checkout_whole() {
    let desk = Desk::new().await;
    desk.listens().await;
    let pull = json!({"pull": {
        "pr": "acme/widgets#12", "head": "c".repeat(40), "way": "beside",
        "agreed": {"their_branch": false, "fork_code": true},
    }});
    let item = desk.world.item(&desk.alice, None, "Round the bill").await;
    let mut from_a_pull = desk.start(item).await;
    from_a_pull["from"] = pull.clone();
    from_a_pull["branch"] = json!("alice/42-round");
    from_a_pull["opens"] = json!("ready");
    let mut given = from_a_pull.clone();
    given["kind"] = json!("start_from");
    given.as_object_mut().unwrap().remove("listener");
    let asked_with = json!({
        "from": {"pull": {"pr": "acme/widgets#12", "way": "beside"}}, "branch": "alice/42-round", "opens": "ready",
    });
    let reported = desk.world.item(&desk.alice, None, "Search is slow").await;
    desk.reports(reported, "waiting_for_person").await;
    let at_its_pull = [
        json!({"kind": "publish", "run": RUN}),
        json!({"kind": "retarget", "run": RUN, "base": "release/2", "moved": true}),
        json!({"kind": "go_on_from", "run": RUN, "head": "d".repeat(40)}),
    ];
    let asked = at_its_pull.map(|ask| (ask.clone(), ask, Value::Null));
    for (ask, mut given, with) in std::iter::once((from_a_pull, given, asked_with)).chain(asked) {
        let placed = desk.asks(ask.clone()).await;
        assert_eq!(placed.status, StatusCode::CREATED, "{}", placed.body);
        let order = &placed.body["order"];
        assert_eq!((&order["kind"], &order["asked"]), (&ask["kind"], &with));
        given["id"] = order["id"].clone();
        assert_eq!(desk.listens().await["waiting"], json!([given]));
        let withdraws = format!("{ORDERS}/{}", order["id"]);
        let browser = &desk.browser;
        done(
            &browser
                .script(&desk.world, Method::DELETE, &withdraws, None)
                .await,
        );
    }
}

#[tokio::test]
async fn a_checkout_that_became_older_is_not_given_what_waits_and_the_page_says_why() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Round the bill").await;
    let older = async || {
        let mut said = listening();
        said.as_object_mut().unwrap().remove("begins_from");
        let path = format!("/v1/run-listeners/{CHECKOUT}");
        desk.world.put(&desk.alice, &path, said).await.body
    };
    let mut ask = desk.start(item).await;
    ask["branch"] = json!("alice/42-round");
    older().await;
    let refused = desk.asks(ask.clone()).await;
    assert_error(&refused, StatusCode::CONFLICT, "starts_unsupported");
    let why = refused.body["error"]["message"].clone();
    assert!(why.as_str().unwrap().contains("alice-mac"), "{why}");

    desk.listens().await;
    let placed = desk.asks(ask).await;
    assert_eq!(placed.status, StatusCode::CREATED, "{}", placed.body);
    let id = &placed.body["order"]["id"];
    assert_eq!(older().await["waiting"], json!([]));
    let take = json!({"listener": CHECKOUT, "run": RUN});
    let taken = desk.says(id, "take", take).await;
    assert_error(&taken, StatusCode::CONFLICT, "starts_unsupported");
    let shown = &desk.control(&desk.browser).await["orders"][0];
    assert_eq!(
        (&shown["standing"], &shown["why"]),
        (&json!("waiting"), &why)
    );
    assert_eq!(
        desk.control_in_ukrainian().await["orders"][0]["why"],
        "На машині alice-mac yw застарий, щоб це робити; оновіть його там і знову запустіть yw run listen."
    );
    assert_eq!(desk.listens().await["waiting"][0]["id"], *id);
}

#[tokio::test]
async fn a_listener_is_told_which_runs_have_an_answer_to_read() {
    let desk = Desk::new().await;
    let (world, alice) = (&desk.world, &desk.alice);
    let item = world.item(alice, None, "Round the bill").await;
    let text = format!(
        "Run {RUN} asks:\n1. Which rate?\n\nAnswer with: yw run answer {RUN} \"<your answer>\"\n\nQuestion turn 1."
    );
    let note = json!({"text": text, "run_note": {"run": RUN, "turn": 1, "kind": "question"}});
    let hold = json!({"run": RUN, "turn": 1});
    let answer = json!({"answer": "20 percent"});
    for (path, body) in [
        (format!("/v1/items/{item}/notes"), note),
        (format!("/v1/items/{item}/run-question-hold"), hold),
        (format!("/v1/run-questions/{item}/{RUN}/1/answer"), answer),
    ] {
        assert_eq!(desk.listens().await["answered"], json!([]));
        let made = world.post(alice, &path, body).await;
        assert!(made.status.is_success(), "{}", made.body);
    }
    assert_eq!(desk.listens().await["answered"], json!([RUN]));
}

#[tokio::test]
async fn nobody_but_its_member_meets_an_order_and_no_token_places_one() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Round the bill").await;
    let worked_on = world.item(&desk.alice, None, "Search is slow").await;
    desk.works_on(worked_on).await;
    desk.listens().await;
    let placed = desk.asks(desk.start(item).await).await;
    let id = placed.body["order"]["id"].as_u64().unwrap();
    let before = desk.control(&desk.browser).await;
    assert_eq!(before["orders"].as_array().unwrap().len(), 1);

    let stop = |run: &str| Some(json!({"kind": "stop", "run": run}));
    let (unknown_id, unknown_run) = (999_999, "r-ffffffffffff");
    for who in [&desk.bob, &desk.carol] {
        let theirs = sign_in(world, who).await;
        let nothing = json!({"listeners": [], "orders": []});
        assert_eq!(desk.control(&theirs).await, nothing);
        let same_checkout = format!("/v1/run-listeners/{CHECKOUT}");
        let told = world.put(who, &same_checkout, listening()).await;
        assert_eq!(told.body["waiting"], json!([]), "{}", told.body);

        let take = json!({"listener": CHECKOUT, "run": RUN});
        let end = json!({"listener": CHECKOUT, "refused": "no"});
        for (alices, unknown) in [
            (
                world
                    .post(who, &format!("/v1/run-orders/{id}/take"), take.clone())
                    .await,
                world
                    .post(who, &format!("/v1/run-orders/{unknown_id}/take"), take)
                    .await,
            ),
            (
                world
                    .post(who, &format!("/v1/run-orders/{id}/end"), end.clone())
                    .await,
                world
                    .post(who, &format!("/v1/run-orders/{unknown_id}/end"), end)
                    .await,
            ),
            (
                theirs
                    .script(world, Method::DELETE, &format!("{ORDERS}/{id}"), None)
                    .await,
                theirs
                    .script(
                        world,
                        Method::DELETE,
                        &format!("{ORDERS}/{unknown_id}"),
                        None,
                    )
                    .await,
            ),
            (
                theirs.script(world, Method::POST, ORDERS, stop(RUN)).await,
                theirs
                    .script(world, Method::POST, ORDERS, stop(unknown_run))
                    .await,
            ),
        ] {
            assert_error(&alices, StatusCode::NOT_FOUND, "not_found");
            let sentence = |answer: &Answer| answer.body["error"]["message"].to_string();
            let named = sentence(&unknown)
                .replace(&unknown_id.to_string(), &id.to_string())
                .replace(unknown_run, RUN);
            assert_eq!(sentence(&alices), named);
        }
    }

    let ask = desk.start(worked_on).await;
    for (method, path) in [
        (Method::GET, CONTROL.to_owned()),
        (Method::POST, ORDERS.to_owned()),
        (Method::DELETE, format!("{ORDERS}/{id}")),
    ] {
        let body = (method == Method::POST).then(|| ask.to_string());
        let bearer = request(method, &path, Some(&desk.alice.token), body);
        let bearer = world.send(bearer, PEER).await;
        assert_error(&bearer, StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let no_route = world.post(&desk.alice, "/v1/run-orders", ask.clone()).await;
    assert_error(&no_route, StatusCode::NOT_FOUND, "not_found");
    let forged = desk
        .browser
        .script_as(world, Method::POST, ORDERS, Some(ask), None)
        .await;
    assert_error(&forged, StatusCode::FORBIDDEN, "form_expired");
    assert_eq!(desk.control(&desk.browser).await, before);
}

#[tokio::test]
async fn a_field_that_breaks_a_rule_is_refused_naming_it_and_an_order_carries_nothing_else() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let listener = format!("/v1/run-listeners/{CHECKOUT}");
    let with = |field: &str, value: Value| {
        let mut body = listening();
        body[field] = value;
        body
    };
    let machine = |id: &str, host: &str| with("machine", json!({"id": id, "host": host}));
    for (path, body, field) in [
        ("/v1/run-listeners/alice-mac", listening(), "checkout"),
        (&listener, machine("alice-mac", "alice-mac"), "machine.id"),
        (&listener, machine(MACHINE, "alice mac"), "machine.host"),
        (&listener, with("repository", json!("a b")), "repository"),
        (&listener, with("room", Value::Null), "room"),
        (&listener, with("resting", json!(["r-question"])), "resting"),
        (&listener, with("lacks", json!(["patience"])), "lacks"),
        (
            &listener,
            with("agents", json!({"usual": "best"})),
            "agents",
        ),
        (
            &listener,
            with(
                "pipelines",
                json!({"plan": {"unfit": "step 'red' says nothing"}}),
            ),
            "pipelines",
        ),
    ] {
        let refused = world.put(&desk.alice, path, body).await;
        assert_field(&refused, field);
        let said = refused.body["error"]["message"].as_str().unwrap();
        assert!(!said.contains("expected"), "{said}");
    }
    let (take, end) = ("/v1/run-orders/7/take", "/v1/run-orders/7/end");
    for (path, body, field) in [
        (take, json!({"listener": "here", "run": RUN}), "listener"),
        (take, json!({"listener": CHECKOUT, "run": "r-1"}), "run"),
        (
            end,
            json!({"listener": CHECKOUT, "refused": "two\nlines"}),
            "refused",
        ),
    ] {
        let refused = world.post(&desk.alice, path, body).await;
        assert_field(&refused, field);
    }
    let mut nowhere = start(1, &"a".repeat(64));
    nowhere["listener"] = json!("alice-mac");
    assert_field(&desk.asks(nowhere).await, "listener");
    assert_field(&desk.asks(start(1, "a title")).await, "seen");
    let mut by_nobody = start(1, &"a".repeat(64));
    by_nobody["profile"] = json!("--quick");
    assert_field(&desk.asks(by_nobody).await, "profile");
    let mut by_no_name = start(1, &"a".repeat(64));
    by_no_name["pipeline"] = json!("--plan");
    assert_field(&desk.asks(by_no_name).await, "pipeline");
    let pull =
        |pr: &str, way: &str| json!({"pull": {"pr": pr, "head": "c".repeat(40), "way": way}});
    for (chosen, field) in [
        (json!({"from": "a fork"}), "from"),
        (json!({"from": pull("#12", "beside")}), "from"),
        (json!({"from": {"run": "r-question"}}), "from"),
        (json!({"branch": "refs/heads/round"}), "branch"),
        (json!({"opens": "closed"}), "opens"),
        (
            json!({"from": pull("acme/widgets#12", "beside"), "base": "main"}),
            "base",
        ),
        (
            json!({"from": pull("acme/widgets#12", "go_on"), "branch": "round"}),
            "branch",
        ),
        (
            json!({"from": pull("acme/widgets#12", "go_on"), "opens": "draft"}),
            "opens",
        ),
    ] {
        let mut ask = start(1, &"a".repeat(64));
        let chosen = chosen.as_object().unwrap().clone();
        ask.as_object_mut().unwrap().extend(chosen);
        let refused = desk.asks(ask).await;
        assert_field(&refused, field);
        let said = refused.body["error"]["message"].as_str().unwrap();
        assert!(!said.contains("expected"), "{said}");
    }
    let mut from_no_branch = start(1, &"a".repeat(64));
    from_no_branch["base"] = json!("HEAD");
    let mut named = Vec::new();
    for ask in [
        from_no_branch,
        json!({"kind": "retarget", "run": RUN, "base": "HEAD"}),
        json!({"kind": "go_on_from", "run": RUN, "head": "9f2c1e7a40b3"}),
    ] {
        let refused = desk.asks(ask).await.body;
        let error = &refused["error"];
        named.push(json!([error["code"], error["details"]["field"]]));
    }
    let of_field = |field| json!(["invalid_request", field]);
    assert_eq!(named, ["base", "base", "head"].map(of_field));
    let stop = json!({"kind": "stop", "run": "r-1"});
    assert_field(&desk.asks(stop).await, "run");
    let more = json!({"kind": "stop", "run": RUN, "command": "ls"});
    assert_error(
        &desk.asks(more).await,
        StatusCode::BAD_REQUEST,
        "invalid_json",
    );
}

fn assert_field(refused: &Answer, field: &str) {
    assert_error(refused, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(refused.body["error"]["details"]["field"], field);
}
