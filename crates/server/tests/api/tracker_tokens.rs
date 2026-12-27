//! The tracker tokens members store, through the real router over a real SQLite file, checked by a
//! scripted stand-in for GitHub: a token stored and its status, the refusals of `set`, a token
//! GitHub starts refusing, a removed member's token, a token under a key that changed, the admins'
//! view, clearing, and that no token reaches an answer or the log.

use std::io::{self, Write};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use time::Duration;
use tracing::Dispatch;
use tracing::level_filters::LevelFilter;
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::util::SubscriberInitExt;

use yw_app::fakes::ScriptedVerifier;
use yw_app::ports::{RefusedReason, TrackerOff, TrackerTokens};
use yw_app::use_cases::{CreateMemberInput, NewMember};
use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_server::commands::logger;

use crate::support::{Answer, PEER, Person, START, World, assert_error, tracker};

const ALICE_TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
const BOB_TOKEN: &str = "ghp_madeUpBobToken000000000000000000002";
const REFUSED_TOKEN: &str = "ghp_madeUpToken0000000000000000000000005";
const NARROW_TOKEN: &str = "ghp_madeUpToken0000000000000000000000003";
const FULL: &[&str] = &["read:org", "repo", "project", "workflow"];

/// A project whose server keeps tracker tokens under the key of bytes `1`, its admin alice and
/// its member bob, and GitHub's answers: alice's token signs in as `alice-gh`, bob's as `bob-gh`,
/// both with every scope yw needs.
struct Tokens {
    world: World,
    verifier: Arc<ScriptedVerifier>,
    alice: Person,
    bob: Person,
}

impl Tokens {
    async fn new() -> Self {
        let verifier = Arc::new(ScriptedVerifier::default());
        verifier.accepts(ALICE_TOKEN, "alice-gh", Some(FULL));
        verifier.accepts(BOB_TOKEN, "bob-gh", Some(FULL));
        let world = World::with_tracker(tracker(1, &verifier)).await;
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        Self {
            world,
            verifier,
            alice,
            bob,
        }
    }

    async fn set(&self, who: &Person, body: &str) -> Answer {
        put_token(&self.world, who, body.as_bytes()).await
    }

    async fn status(&self, who: &Person) -> Value {
        let answer = self.world.get(who, "/v1/tracker/token").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["token"].clone()
    }

    /// The subjects of the conversations yw started that reach `who`.
    async fn told(&self, who: &Person) -> Vec<String> {
        let answer = self.world.get(who, "/v1/threads").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["threads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|summary| summary["thread"]["subject"].as_str().unwrap().to_owned())
            .filter(|subject| subject.contains("token"))
            .collect()
    }
}

/// `PUT /v1/tracker/token` as `who`, its body `body` as plain text.
async fn put_token(world: &World, who: &Person, body: &[u8]) -> Answer {
    let request = Request::builder()
        .method(Method::PUT)
        .uri("/v1/tracker/token")
        .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(body.to_vec()))
        .unwrap();
    world.send(request, PEER).await
}

/// Whether `text` holds any eight bytes of `secret` in a row.
fn shows_part_of(text: &str, secret: &str) -> bool {
    secret
        .as_bytes()
        .windows(8)
        .any(|part| text.as_bytes().windows(8).any(|window| window == part))
}

#[tokio::test]
async fn a_token_github_accepts_is_stored_and_its_status_names_the_login_and_scopes_never_the_token()
 {
    let tokens = Tokens::new().await;
    let set = tokens.set(&tokens.alice, &format!("{ALICE_TOKEN}\n")).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    assert_eq!(set.body["token"]["login"], "alice-gh");
    let status = tokens.status(&tokens.alice).await;
    assert_eq!(
        status,
        json!({
            "state": "usable",
            "login": "alice-gh",
            "scopes": ["read:org", "repo", "project", "workflow"],
            "set_at": "2026-03-02T09:00:00Z",
            "last_used_at": null,
            "refused_at": null,
            "refused_reason": null,
        })
    );
    for shown in [set.body.to_string(), status.to_string()] {
        assert!(!shows_part_of(&shown, ALICE_TOKEN), "{shown}");
    }
    let members = tokens.world.get(&tokens.alice, "/v1/members").await;
    assert_eq!(
        members.body["members"][0]["external_login"], "alice-gh",
        "a member with no outside login recorded is known by the token's from now on"
    );
}

#[tokio::test]
async fn a_token_github_refuses_or_cannot_check_stores_nothing_and_the_answer_says_why() {
    let refused = Tokens::new().await;
    let answer = refused.set(&refused.alice, REFUSED_TOKEN).await;
    assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "token_refused");
    assert!(
        answer.body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("GitHub refused"),
        "{}",
        answer.body
    );
    assert_eq!(refused.status(&refused.alice).await["state"], "none");

    let unreachable = Tokens::new().await;
    unreachable.verifier.unreachable();
    let answer = unreachable.set(&unreachable.alice, ALICE_TOKEN).await;
    assert_error(
        &answer,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(
        unreachable.status(&unreachable.alice).await["state"],
        "none"
    );
}

#[tokio::test]
async fn without_a_token_key_every_token_route_answers_tracker_off_with_the_reason() {
    let world = World::new().await;
    let alice = world.project("widgets", "alice").await;
    let answers = [
        put_token(&world, &alice, ALICE_TOKEN.as_bytes()).await,
        world.get(&alice, "/v1/tracker/token").await,
        world.delete(&alice, "/v1/tracker/token").await,
        world.get(&alice, "/v1/tracker/tokens").await,
    ];
    for answer in &answers {
        assert_error(answer, StatusCode::CONFLICT, "tracker_off");
        let message = answer.body["error"]["message"].as_str().unwrap();
        assert!(message.contains("YW_TOKEN_KEY_FILE"), "{message}");
    }

    let unchecked = World::with_tracker(TrackerTokens::Off(TrackerOff::NoVerifier)).await;
    let alice = unchecked.project("widgets", "alice").await;
    let answer = put_token(&unchecked, &alice, ALICE_TOKEN.as_bytes()).await;
    assert_error(&answer, StatusCode::CONFLICT, "tracker_off");
    let message = answer.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("cannot check"), "{message}");
}

#[tokio::test]
async fn a_token_lacking_a_scope_is_refused_naming_it_and_the_command_that_adds_it() {
    let tokens = Tokens::new().await;
    tokens.verifier.accepts(
        NARROW_TOKEN,
        "alice-gh",
        Some(&["gist", "read:org", "repo", "workflow"]),
    );
    let answer = tokens.set(&tokens.alice, NARROW_TOKEN).await;
    assert_error(
        &answer,
        StatusCode::UNPROCESSABLE_ENTITY,
        "token_scope_missing",
    );
    assert_eq!(
        answer.body["error"]["details"]["missing"],
        json!(["project"])
    );
    let message = answer.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("gh auth refresh -s project"), "{message}");
    assert_eq!(tokens.status(&tokens.alice).await["state"], "none");
}

#[tokio::test]
async fn a_login_another_member_stores_is_refused() {
    let tokens = Tokens::new().await;
    let set = tokens.set(&tokens.alice, ALICE_TOKEN).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let answer = tokens.set(&tokens.bob, ALICE_TOKEN).await;
    assert_error(&answer, StatusCode::CONFLICT, "token_login_taken");
    assert_eq!(tokens.status(&tokens.bob).await["state"], "none");
    assert_eq!(tokens.status(&tokens.alice).await["state"], "usable");
}

#[tokio::test]
async fn a_login_other_than_the_one_the_member_is_known_by_is_refused_whatever_its_case_is_not() {
    let tokens = Tokens::new().await;
    let created = tokens
        .world
        .app
        .create_member
        .execute(
            &tokens.alice.actor,
            CreateMemberInput {
                member: NewMember {
                    handle: Handle::parse("carol").unwrap(),
                    display_name: DisplayName::parse("Carol").unwrap(),
                    external_login: Some(ExternalLogin::parse("carol-gh").unwrap()),
                },
                role: Role::Member,
            },
        )
        .await
        .unwrap();
    let carol = tokens.world.sign_in(created.token.expose()).await;
    let answer = tokens.set(&carol, BOB_TOKEN).await;
    assert_error(&answer, StatusCode::CONFLICT, "token_login_mismatch");
    let message = answer.body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("bob-gh") && message.contains("carol-gh"),
        "{message}"
    );
    assert_eq!(tokens.status(&carol).await["state"], "none");

    tokens
        .verifier
        .accepts(NARROW_TOKEN, "Carol-GH", Some(FULL));
    let set = tokens.set(&carol, NARROW_TOKEN).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
}

#[tokio::test]
async fn a_token_github_starts_refusing_is_marked_refused_its_member_told_once_and_a_new_one_clears_it()
 {
    let tokens = Tokens::new().await;
    let (project, alice) = (tokens.alice.actor.project, tokens.alice.actor.member);
    tokens.set(&tokens.alice, ALICE_TOKEN).await;
    let credentials = &tokens.world.credentials;
    let usable = credentials
        .usable_token(project, alice)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(usable.token.expose(), ALICE_TOKEN);

    let refused_at = START + Duration::minutes(5);
    tokens.world.fakes.clock.set(refused_at);
    for _ in 0..2 {
        credentials
            .mark_token_refused(
                project,
                alice,
                &usable.stamp,
                refused_at,
                RefusedReason::Refused,
            )
            .await
            .unwrap();
    }
    let status = tokens.status(&tokens.alice).await;
    assert_eq!(status["state"], "refused");
    assert_eq!(status["refused_reason"], "refused");
    assert_eq!(status["refused_at"], "2026-03-02T09:05:00Z");
    assert!(
        credentials
            .usable_token(project, alice)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(tokens.told(&tokens.alice).await.len(), 1, "told once");
    assert!(tokens.told(&tokens.bob).await.is_empty(), "nobody else");

    tokens.set(&tokens.alice, ALICE_TOKEN).await;
    let status = tokens.status(&tokens.alice).await;
    assert_eq!(status["state"], "usable");
    assert_eq!(status["refused_at"], Value::Null);
    assert!(
        credentials
            .usable_token(project, alice)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_removed_members_token_is_gone() {
    let tokens = Tokens::new().await;
    let (project, bob) = (tokens.bob.actor.project, tokens.bob.actor.member);
    tokens.set(&tokens.bob, BOB_TOKEN).await;
    tokens
        .world
        .app
        .remove_member
        .execute(&tokens.alice.actor, &Handle::parse("bob").unwrap())
        .await
        .unwrap();
    let mut tx = yw_app::ports::Store::read(&*tokens.world.store)
        .await
        .unwrap();
    assert_eq!(tx.tracker_token(project, bob).await.unwrap(), None);
    drop(tx);
    assert!(
        tokens
            .world
            .credentials
            .usable_token(project, bob)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_token_stored_under_another_key_reads_as_set_it_again_and_its_member_is_told_once() {
    let tokens = Tokens::new().await;
    let (project, alice) = (tokens.alice.actor.project, tokens.alice.actor.member);
    tokens.set(&tokens.alice, ALICE_TOKEN).await;
    let restarted = tokens.world.rewired(tracker(2, &tokens.verifier));
    let status = restarted.get(&tokens.alice, "/v1/tracker/token").await;
    assert_eq!(
        status.body["token"]["state"], "set_again",
        "{}",
        status.body
    );
    for _ in 0..2 {
        assert!(
            restarted
                .credentials
                .usable_token(project, alice)
                .await
                .unwrap()
                .is_none()
        );
    }
    let again = Tokens {
        world: restarted,
        verifier: tokens.verifier.clone(),
        alice: tokens.alice.clone(),
        bob: tokens.bob.clone(),
    };
    assert_eq!(again.told(&again.alice).await.len(), 1, "told once");
    again.set(&again.alice, ALICE_TOKEN).await;
    assert_eq!(again.status(&again.alice).await["state"], "usable");
    assert!(
        again
            .world
            .credentials
            .usable_token(project, alice)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn admins_see_every_members_token_standing_and_never_a_token() {
    let tokens = Tokens::new().await;
    tokens.set(&tokens.alice, ALICE_TOKEN).await;
    tokens.set(&tokens.bob, BOB_TOKEN).await;
    tokens
        .world
        .member(&tokens.alice, "carol", Role::Member)
        .await;
    let listed = tokens.world.get(&tokens.alice, "/v1/tracker/tokens").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(
        listed.body,
        json!({"members": [
            {"handle": "alice", "login": "alice-gh", "state": "usable", "usable": true},
            {"handle": "bob", "login": "bob-gh", "state": "usable", "usable": true},
            {"handle": "carol", "login": null, "state": "none", "usable": false},
        ]})
    );
    let refused = tokens.world.get(&tokens.bob, "/v1/tracker/tokens").await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
}

#[tokio::test]
async fn a_cleared_token_is_gone() {
    let tokens = Tokens::new().await;
    tokens.set(&tokens.alice, ALICE_TOKEN).await;
    let cleared = tokens
        .world
        .delete(&tokens.alice, "/v1/tracker/token")
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
    assert_eq!(cleared.body, json!({"removed": true}));
    assert_eq!(tokens.status(&tokens.alice).await["state"], "none");
    let again = tokens
        .world
        .delete(&tokens.alice, "/v1/tracker/token")
        .await;
    assert_eq!(again.body, json!({"removed": false}));
}

#[tokio::test]
async fn a_tokens_use_is_recorded_at_most_once_a_minute() {
    let tokens = Tokens::new().await;
    let (project, alice) = (tokens.alice.actor.project, tokens.alice.actor.member);
    tokens.set(&tokens.alice, ALICE_TOKEN).await;
    let credentials = &tokens.world.credentials;
    for (after, recorded) in [
        (Duration::ZERO, "2026-03-02T09:00:00Z"),
        (Duration::seconds(59), "2026-03-02T09:00:00Z"),
        (Duration::seconds(60), "2026-03-02T09:01:00Z"),
    ] {
        credentials
            .mark_used(project, alice, START + after)
            .await
            .unwrap();
        assert_eq!(
            tokens.status(&tokens.alice).await["last_used_at"],
            recorded,
            "{after}"
        );
    }
}

/// A second log, which keeps nothing. While a process has one log, whether a line is written at all
/// is settled for every thread by the first thread to reach it, and the other tests of this binary
/// run on threads without a log. With two, every line asks each log there is.
static BESIDE: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(tracing_subscriber::registry()));

/// Everything the log wrote, shared with the writer the log is given.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    /// Starts the capture of what this thread logs, for as long as the guard lives.
    fn listen(&self) -> DefaultGuard {
        LazyLock::force(&BESIDE);
        let writer = self.clone();
        logger(LevelFilter::TRACE, move || writer.clone()).set_default()
    }

    fn text(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_token_reaches_an_answer_or_the_log_whatever_the_body() {
    let captured = Captured::default();
    let _log = captured.listen();
    let tokens = Tokens::new().await;
    // A line another thread was reaching while the capture started may have asked no log; it asks
    // again now.
    tracing::callsite::rebuild_interest_cache();
    let stored = tokens.set(&tokens.alice, ALICE_TOKEN).await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    let as_json = json!({ "token": ALICE_TOKEN }).to_string();
    let malformed = tokens.set(&tokens.alice, &as_json).await;
    assert_error(&malformed, StatusCode::BAD_REQUEST, "invalid_token_body");
    let doubled = tokens
        .set(&tokens.alice, &format!("{ALICE_TOKEN} {ALICE_TOKEN}"))
        .await;
    assert_error(&doubled, StatusCode::BAD_REQUEST, "invalid_token_body");
    let large = tokens.set(&tokens.alice, &ALICE_TOKEN.repeat(40)).await;
    assert_error(&large, StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");

    let log = captured.text();
    assert_eq!(
        log.matches("finished processing request").count(),
        4,
        "each request is in the log: {log}"
    );
    for shown in [
        stored.body.to_string(),
        malformed.body.to_string(),
        doubled.body.to_string(),
        large.body.to_string(),
        log,
    ] {
        assert!(!shows_part_of(&shown, ALICE_TOKEN), "{shown}");
    }
}
