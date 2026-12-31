use std::sync::Barrier;
use std::thread;

use tokio::join;
use yw_domain::handle::Handle;
use yw_domain::member::Role;
use yw_domain::notify::ChannelKind;

use super::*;
use crate::use_cases::testing::{Env, START};
use crate::use_cases::{ManageChannels, RemoveMember, ResolveUiSession, RevokeToken, RotateToken};

/// Whether a browser has a live session under this id.
async fn is_live(env: &Env, session: &SecretToken) -> bool {
    let resolve = ResolveUiSession::new(&env.deps);
    resolve.look(session.expose()).await.is_ok()
}

/// The person's choice of this member of `project`.
fn chosen(who: &Actor, project: &str) -> Chosen {
    Chosen {
        member: who.member,
        project: ProjectSlug::parse(project).unwrap(),
    }
}

fn mailbox(address: &str) -> MailAddress {
    MailAddress::parse(address).unwrap()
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
        let let_in = tickets.look(ticket).await.unwrap();
        assert_eq!(let_in.by, LinkSource::Terminal);
        assert_eq!(let_in.members, std::slice::from_ref(&env.bob.actor));
    }
    let bob = chosen(&env.bob.actor, "widgets");
    let (one, other) = join!(
        tickets.exchange(ticket, &bob, None, None),
        tickets.exchange(ticket, &bob, None, None),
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
async fn of_the_tickets_a_member_asks_for_at_one_moment_one_is_left() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    for _ in 0..500 {
        let at_once = Barrier::new(4);
        thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| {
                    at_once.wait();
                    tickets.issue(&env.bob.actor).unwrap();
                });
            }
        });
        assert_eq!(tickets.lock().len(), 1);
    }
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
        let alice = chosen(&env.alice.actor, "widgets");
        let exchanged = tickets.exchange(dead, &alice, None, None).await;
        assert_eq!(code(exchanged), "ticket_gone", "{dead}");
    }

    env.advance(Duration::seconds(59));
    tickets.look(newest.ticket.expose()).await.unwrap();
    env.advance(Duration::seconds(1));
    let late = tickets.look(newest.ticket.expose()).await;
    assert_eq!(code(late), "ticket_gone");
    assert_eq!(tickets.forget(), 3);
    assert_eq!(tickets.forget(), 0);
}

#[tokio::test]
async fn whoever_is_signed_in_in_the_browser_stays_until_they_agree_and_the_ticket_waits() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    let as_alice = chosen(&env.alice.actor, "widgets");
    let as_bob = chosen(&env.bob.actor, "widgets");
    let at_bobs = tickets.issue(&env.bob.actor).unwrap();
    let held = tickets
        .exchange(at_bobs.ticket.expose(), &as_bob, None, None)
        .await
        .unwrap();
    let browser = Some(held.secret.expose());
    let bob = InProject {
        project: env.bob.actor.project,
        record: env.bob.actor.member,
    };

    let of_alice = tickets.issue(&env.alice.actor).unwrap();
    let ticket = of_alice.ticket.expose();
    let asked = tickets.exchange(ticket, &as_alice, browser, Some(bob.clone()));
    let asked = asked.await;
    assert_eq!(code(asked), "signed_in_already");
    assert!(is_live(&env, &held.secret).await);
    let own = tickets.issue(&env.bob.actor).unwrap();
    let again = tickets.exchange(own.ticket.expose(), &as_bob, browser, Some(bob));
    let again = again.await.unwrap();
    assert_eq!(again.secret.expose(), held.secret.expose());

    let agreed = tickets.exchange(ticket, &as_alice, browser, None);
    let agreed = agreed.await.unwrap();
    assert_eq!(agreed.actor, env.alice.actor);
    assert!(!is_live(&env, &held.secret).await);
}

#[tokio::test]
async fn an_integration_gets_no_ticket() {
    let env = Env::new().await;
    let tickets = SignInTickets::new(&env.deps);
    assert_eq!(code(tickets.issue(&env.importer)), "forbidden");
}

#[tokio::test]
async fn a_link_from_a_mail_signs_in_whoever_the_person_is_of_those_who_let_that_address() {
    let env = Env::new().await;
    let erin = env.admin_of("globex", "erin").await;
    let carol = env.signed_in("carol", Role::Member).await;
    env.signs_in_by(&env.bob.actor, "team@example.com").await;
    env.signs_in_by(&erin, "team@example.com").await;
    env.signs_in_by(&carol, "Team@example.com").await;
    let tickets = SignInTickets::new(&env.deps);
    let issued = tickets.issue_to(mailbox("team@example.com"));
    let ticket = issued.ticket.expose();

    let let_in = tickets.look(ticket).await.unwrap();
    assert_eq!(let_in.by, LinkSource::Mail);
    let mut members = let_in.members;
    members.sort_by_key(|one| one.project != env.project);
    assert_eq!(members, [env.bob.actor.clone(), erin.clone()]);
    for nobody in [
        chosen(&carol, "widgets"),
        chosen(&erin, "widgets"),
        chosen(&erin, "acme"),
    ] {
        let refused = tickets.exchange(ticket, &nobody, None, None).await;
        assert_eq!(code(refused), "ticket_gone", "{nobody:?}");
    }

    let removed = RemoveMember::new(&env.deps);
    let bob = Handle::parse("bob").unwrap();
    removed.execute(&env.alice.actor, &bob).await.unwrap();
    let as_bob = chosen(&env.bob.actor, "widgets");
    let gone = tickets.exchange(ticket, &as_bob, None, None).await;
    assert_eq!(code(gone), "ticket_gone", "nobody is let in in their place");
    let as_erin = chosen(&erin, "globex");
    let opened = tickets
        .exchange(ticket, &as_erin, None, None)
        .await
        .unwrap();
    assert_eq!(opened.actor, erin, "the refusals spent nothing");
    assert!(is_live(&env, &opened.secret).await);
    assert_eq!(code(tickets.look(ticket).await), "ticket_gone");
}

#[tokio::test]
async fn links_to_one_mailbox_work_side_by_side_for_a_quarter_of_an_hour_until_one_is_used() {
    let env = Env::new().await;
    env.signs_in_by(&env.bob.actor, "bob@example.com").await;
    env.signs_in_by(&env.alice.actor, "alice@example.com").await;
    let tickets = SignInTickets::new(&env.deps);
    let of_alice = tickets.issue_to(mailbox("alice@example.com"));
    let of_a_terminal = tickets.issue(&env.bob.actor).unwrap();
    let older = tickets.issue_to(mailbox("bob@example.com"));
    let newer = tickets.issue_to(mailbox("bob@example.com"));

    let as_bob = chosen(&env.bob.actor, "widgets");
    let opened = tickets.exchange(older.ticket.expose(), &as_bob, None, None);
    assert_eq!(opened.await.unwrap().actor, env.bob.actor);
    let used_up = tickets.look(newer.ticket.expose()).await;
    assert_eq!(code(used_up), "ticket_gone");
    tickets.look(of_a_terminal.ticket.expose()).await.unwrap();

    env.advance(Duration::seconds(14 * 60 + 59));
    tickets.look(of_alice.ticket.expose()).await.unwrap();
    env.advance(Duration::seconds(1));
    assert_eq!(of_alice.expires_at, env.now());
    let late = tickets.look(of_alice.ticket.expose()).await;
    assert_eq!(code(late), "ticket_gone");
}

/// What ends that a link sent to bob's address signs him in.
#[derive(Debug, Clone, Copy)]
enum Ending {
    TokenReplaced,
    TokenRevoked,
    AddressRemoved,
    AnotherAddress,
    ProjectMoved,
}

#[tokio::test]
async fn a_link_from_a_mail_signs_in_only_while_its_member_could_get_one() {
    for ending in [
        Ending::TokenReplaced,
        Ending::TokenRevoked,
        Ending::AddressRemoved,
        Ending::AnotherAddress,
        Ending::ProjectMoved,
    ] {
        let env = Env::new().await;
        let bob = &env.bob.actor;
        env.signs_in_by(bob, "bob@example.com").await;
        let tickets = SignInTickets::new(&env.deps);
        let issued = tickets.issue_to(mailbox("bob@example.com"));
        let ticket = issued.ticket.expose();
        let let_in = tickets.look(ticket).await.unwrap();
        assert_eq!(let_in.members, std::slice::from_ref(bob), "{ending:?}");

        match ending {
            Ending::TokenReplaced => {
                let rotate = RotateToken::new(&env.deps);
                let handle = Handle::parse("bob").unwrap();
                rotate.execute(&env.alice.actor, &handle).await.unwrap();
            }
            Ending::TokenRevoked => {
                let mut tx = env.deps.store.read().await.unwrap();
                let tokens = tx.tokens_of(env.project, bob.member).await.unwrap();
                drop(tx);
                let [token] = tokens.try_into().unwrap();
                let revoke = RevokeToken::new(&env.deps);
                revoke
                    .execute(&env.alice.actor, token.prefix)
                    .await
                    .unwrap();
            }
            Ending::AddressRemoved => {
                let channels = ManageChannels::new(&env.deps);
                assert!(channels.remove(bob, ChannelKind::Email).await.unwrap());
            }
            Ending::AnotherAddress => env.signs_in_by(bob, "robert@example.com").await,
            Ending::ProjectMoved => env.move_away(None).await,
        }
        assert_eq!(
            code(tickets.look(ticket).await),
            "ticket_gone",
            "{ending:?}"
        );
    }
}

#[tokio::test]
async fn a_project_that_is_to_be_deleted_lets_its_members_in_by_mail_until_its_time_ran_out() {
    let env = Env::new().await;
    env.signs_in_by(&env.bob.actor, "bob@example.com").await;
    let tickets = SignInTickets::new(&env.deps);
    env.ends(None).await;
    env.advance(Duration::days(7) - Duration::seconds(1));
    let issued = tickets.issue_to(mailbox("bob@example.com"));
    let let_in = tickets.look(issued.ticket.expose()).await.unwrap();
    assert_eq!(let_in.members, std::slice::from_ref(&env.bob.actor));
    env.advance(Duration::seconds(1));
    let over = tickets.look(issued.ticket.expose()).await;
    assert_eq!(code(over), "ticket_gone");
}
