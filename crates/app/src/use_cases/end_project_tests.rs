use time::Duration;

use yw_domain::handle::Handle;
use yw_domain::member::{PersonRole, Role};

use super::*;
use crate::actor::Actor;
use crate::use_cases::testing::{Env, set_ends};
use crate::use_cases::{
    Authenticate, EventCursor, FollowEvents, Invitations, InviteInput, JoinProject, OpenUiSession,
    ResolveUiSession, RotateToken,
};

fn slug(text: &str) -> ProjectSlug {
    ProjectSlug::parse(text).unwrap()
}

/// The time the project has left, if it has one.
async fn time_of(env: &Env) -> Option<Ends> {
    env.stored().await.ends
}

#[tokio::test]
async fn a_project_has_a_week_from_the_first_request_and_takes_changes_again_once_it_is_kept() {
    let env = Env::new().await;
    let end = EndProject::new(&env.deps);
    let alice = &env.alice.actor;
    let carol = env.signed_in("carol", Role::Admin).await;
    let before = env.events().await.len();
    let woken = env.fakes.notifier.calls().len();

    let other = end.begin(alice, &slug("gadgets")).await.unwrap_err();
    assert_eq!(other.code(), "slug_differs");
    assert_eq!(time_of(&env).await, None);

    let asked = env.now();
    let ends = end.begin(alice, &slug("widgets")).await.unwrap();
    assert_eq!(ends, Ends::begun(asked, Some(alice.member)));
    env.advance(Duration::days(1));
    let again = end.begin(&carol, &slug("widgets")).await.unwrap();
    assert_eq!(again, ends, "a second request moves nothing");
    assert_eq!(time_of(&env).await, Some(ends));
    let refused = env.bob_writes("Written meanwhile").await.unwrap_err();
    assert_eq!(refused.code(), "project_ends");

    for _ in 0..2 {
        end.keep(&carol).await.unwrap();
        assert_eq!(time_of(&env).await, None);
    }
    let events = [
        EventKind::ProjectEnding(ProjectEnding {
            at: ends.at,
            by: Some(alice.member),
        }),
        EventKind::ProjectKept(ProjectKept {
            by: Some(carol.member),
        }),
    ];
    assert_eq!(env.kinds_after(before).await, events);
    assert_eq!(env.fakes.notifier.calls().len(), woken + 2);
    env.bob_writes("Written after").await.unwrap();
}

#[tokio::test]
async fn a_project_that_moved_can_be_deleted_too() {
    let env = Env::new().await;
    env.move_away(None).await;
    let end = EndProject::new(&env.deps);
    let ends = end.begin(&env.alice.actor, &slug("widgets")).await.unwrap();
    assert_eq!(time_of(&env).await, Some(ends));
}

#[tokio::test]
async fn only_a_project_that_takes_no_changes_is_erased_without_waiting() {
    let env = Env::new().await;
    let end = EndProject::new(&env.deps);
    let operator = env.operator();
    let refused = end.at_once(&operator).await.unwrap_err();
    assert_eq!(refused.code(), "project_in_use");
    assert_eq!(time_of(&env).await, None);

    let asked = env.ends(Some(env.alice.actor.member)).await;
    env.advance(Duration::days(1));
    let now = env.now();
    let ends = end.at_once(&operator).await.unwrap();
    assert_eq!(ends, Ends { at: now, ..asked });
    assert_eq!(time_of(&env).await, Some(ends));
    env.advance(Duration::days(1));
    let again = end.at_once(&operator).await.unwrap();
    assert_eq!(again, ends, "its time ran out already");

    set_ends(&*env.deps.store, env.project, None).await;
    env.move_away(None).await;
    let ends = end.at_once(&operator).await.unwrap();
    assert_eq!((ends.at, ends.by), (env.now(), None));
    assert_eq!(time_of(&env).await, Some(ends));
}

/// Every way to come to the project that needs no more than what a member or an invited person has.
struct Doors {
    token: String,
    session: String,
    actor: Actor,
    invitation: String,
}

impl Doors {
    async fn of(env: &Env) -> Self {
        let admin = &env.alice.actor;
        let bob = Handle::parse("bob").unwrap();
        let token = RotateToken::new(&env.deps).execute(admin, &bob).await;
        let token = token.unwrap().token.expose().to_owned();
        let session = OpenUiSession::new(&env.deps).execute(&token, None).await;
        let input = InviteInput {
            role: PersonRole::Member,
            mail_to: None,
        };
        let invitation = Invitations::new(&env.deps).make(admin, input).await;
        Self {
            session: session.unwrap().secret.expose().to_owned(),
            actor: Authenticate::new(&env.deps).execute(&token).await.unwrap(),
            token,
            invitation: invitation.unwrap().secret.expose().to_owned(),
        }
    }

    /// What each door answers: `open`, or the code of its refusal.
    async fn tried(&self, env: &Env) -> Vec<(&'static str, &'static str)> {
        fn told<T>(answer: Result<T, AppError>) -> &'static str {
            answer.map_or_else(|refused| refused.code(), |_| "open")
        }
        let sessions = ResolveUiSession::new(&env.deps);
        let (deps, join) = (&env.deps, JoinProject::new(&env.deps));
        let follow = FollowEvents::new(deps);
        let read = follow.execute(&self.actor, EventCursor::Latest, 1);
        vec![
            ("events", told(read.await)),
            (
                "token",
                told(Authenticate::new(deps).execute(&self.token).await),
            ),
            ("look", told(sessions.look(&self.session).await)),
            (
                "sign in",
                told(OpenUiSession::new(deps).execute(&self.token, None).await),
            ),
            ("invitation", told(join.look(&self.invitation).await)),
            ("join", told(env.joins(&self.invitation, "dave", '4').await)),
            ("session", told(sessions.execute(&self.session).await)),
        ]
    }
}

#[tokio::test]
async fn once_its_time_ran_out_nobody_finds_the_project_and_the_operator_can_still_keep_it() {
    let env = Env::new().await;
    env.advance(Duration::days(6));
    let doors = Doors::of(&env).await;
    let since = env.now() - Ends::LASTS + Duration::seconds(1);
    let ends = Ends::begun(since, None);
    set_ends(&*env.deps.store, env.project, Some(ends)).await;
    for (door, answer) in doors.tried(&env).await {
        let closed = ["invitation", "join"].contains(&door);
        let expected = if closed { "project_ends" } else { "open" };
        assert_eq!(answer, expected, "{door}, a second before");
    }
    env.advance(Duration::seconds(1));
    for (door, answer) in doors.tried(&env).await {
        let expected = match door {
            "invitation" | "join" => "invitation_gone",
            _ => "unauthorized",
        };
        assert_eq!(answer, expected, "{door}, once its time ran out");
    }

    let end = EndProject::new(&env.deps);
    let operator = env.operator();
    end.keep(&operator).await.unwrap();
    let after = doors.tried(&env).await;
    for (door, answer) in after {
        assert_eq!(answer, "open", "{door}, once it is kept");
    }

    let erasing = Ends {
        erasing_since: Some(env.now()),
        ..ends
    };
    set_ends(&*env.deps.store, env.project, Some(erasing)).await;
    let refused = end.keep(&operator).await.unwrap_err();
    assert_eq!(refused.code(), "project_being_erased");
    assert_eq!(time_of(&env).await, Some(erasing));
}
