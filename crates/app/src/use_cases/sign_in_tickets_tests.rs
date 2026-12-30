use tokio::join;
use yw_domain::handle::Handle;
use yw_domain::member::Role;

use super::*;
use crate::use_cases::testing::{Env, START};
use crate::use_cases::{RemoveMember, ResolveUiSession, RotateToken};

/// Whether a browser has a live session under this id.
async fn is_live(env: &Env, session: &SecretToken) -> bool {
    let resolve = ResolveUiSession::new(&env.deps);
    resolve.look(session.expose()).await.is_ok()
}

fn code<T: std::fmt::Debug>(refused: Result<T, AppError>) -> &'static str {
    refused.unwrap_err().code()
}

#[tokio::test]
async fn a_ticket_signs_a_browser_in_once_as_the_member_and_under_the_token_it_was_asked_with() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    let issued = tickets.issue(&env.bob.actor).unwrap();
    assert_eq!(issued.expires_at, START + Duration::minutes(1));
    let ticket = issued.ticket.expose();
    for _ in 0..2 {
        assert_eq!(tickets.look(ticket).await.unwrap(), env.bob.actor);
    }
    let (one, other) = join!(
        tickets.exchange(ticket, None, None),
        tickets.exchange(ticket, None, None),
    );
    let (opened, second) = match (one, other) {
        (Ok(opened), second) | (second, Ok(opened)) => (opened, second),
        neither => panic!("nobody is signed in: {neither:?}"),
    };
    assert_eq!(code(second), "ticket_gone");
    assert_eq!(opened.actor, env.bob.actor);
    assert!(is_live(&env, &opened.secret).await);

    let handle = Handle::parse("bob").unwrap();
    let rotate = RotateToken::new(&env.deps);
    rotate.execute(&env.alice.actor, &handle).await.unwrap();
    assert!(!is_live(&env, &opened.secret).await);
}

#[tokio::test]
async fn a_ticket_that_is_unknown_late_replaced_or_of_a_token_out_of_use_signs_nobody_in() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    let bob = Handle::parse("bob").unwrap();
    let carol = env.signed_in("carol", Role::Member).await;
    let replaced = tickets.issue(&env.alice.actor).unwrap();
    let newest = tickets.issue(&env.alice.actor).unwrap();
    let of_an_old_token = tickets.issue(&env.bob.actor).unwrap();
    RotateToken::new(&env.deps)
        .execute(&env.alice.actor, &bob)
        .await
        .unwrap();
    let of_nobody = tickets.issue(&carol).unwrap();
    RemoveMember::new(&env.deps)
        .execute(&env.alice.actor, &Handle::parse("carol").unwrap())
        .await
        .unwrap();
    let unknown = format!("yw_{}", "u".repeat(43));
    for dead in [
        "",
        "yw_short",
        &unknown,
        replaced.ticket.expose(),
        of_an_old_token.ticket.expose(),
        of_nobody.ticket.expose(),
    ] {
        assert_eq!(code(tickets.look(dead).await), "ticket_gone", "{dead}");
        let exchanged = tickets.exchange(dead, None, None).await;
        assert_eq!(code(exchanged), "ticket_gone", "{dead}");
    }

    env.advance(Duration::seconds(59));
    tickets.look(newest.ticket.expose()).await.unwrap();
    env.advance(Duration::seconds(1));
    let late = tickets.exchange(newest.ticket.expose(), None, None).await;
    assert_eq!(code(late), "ticket_gone");
    assert_eq!(tickets.forget(), 3);
    assert_eq!(tickets.forget(), 0);
}

#[tokio::test]
async fn whoever_is_signed_in_in_the_browser_stays_until_they_agree_and_the_ticket_waits() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    let at_bobs = tickets.issue(&env.bob.actor).unwrap();
    let held = tickets
        .exchange(at_bobs.ticket.expose(), None, None)
        .await
        .unwrap();
    let browser = Some(held.secret.expose());
    let bob = InProject {
        project: env.bob.actor.project,
        record: env.bob.actor.member,
    };

    let of_alice = tickets.issue(&env.alice.actor).unwrap();
    let ticket = of_alice.ticket.expose();
    let asked = tickets.exchange(ticket, browser, Some(bob.clone())).await;
    assert_eq!(code(asked), "signed_in_already");
    assert!(is_live(&env, &held.secret).await);
    let own = tickets.issue(&env.bob.actor).unwrap();
    let again = tickets.exchange(own.ticket.expose(), browser, Some(bob));
    let again = again.await.unwrap();
    assert_eq!(again.secret.expose(), held.secret.expose());

    let agreed = tickets.exchange(ticket, browser, None).await.unwrap();
    assert_eq!(agreed.actor, env.alice.actor);
    assert!(!is_live(&env, &held.secret).await);
}

#[tokio::test]
async fn an_integration_gets_no_ticket() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    assert_eq!(code(tickets.issue(&env.importer)), "forbidden");
}
