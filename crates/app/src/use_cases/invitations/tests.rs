use std::sync::Arc;

use time::Duration;

use yw_domain::event::{EventKind, InvitationMade, InvitationWithdrawn};
use yw_domain::handle::Handle;
use yw_domain::invitation::InvitationEnd;
use yw_domain::member::Role;
use yw_domain::notify::SendFailureKind;

use super::*;
use crate::actor::Actor;
use crate::fakes::FakeMailer;
use crate::ports::{FailureReason, SendFailure};
use crate::public_url::PublicUrl;
use crate::use_cases::testing::Env;
use crate::use_cases::{
    ChangeRole, ChangeRoleInput, JoinProject, RemoveMember, RevokeToken, RotateToken,
};

/// An invitation of a member, which goes to this address when there is one.
fn invite(mail_to: Option<&str>) -> InviteInput {
    InviteInput {
        role: PersonRole::Member,
        mail_to: mail_to.map(|to| MailAddress::parse(to).unwrap()),
    }
}

/// The project on a server that sends mail.
async fn with_mail() -> (Env, Dependencies, Arc<FakeMailer>) {
    let env = Env::new().await;
    let mailer = Arc::new(FakeMailer::default());
    let deps = Dependencies {
        mailer: Some(mailer.clone()),
        public_url: Some(PublicUrl::parse("https://yw.example.com").unwrap()),
        ..env.deps.clone()
    };
    (env, deps, mailer)
}

#[tokio::test]
async fn an_invitation_goes_by_mail_with_its_link_and_is_told_of_without_either() {
    let (env, deps, mailer) = with_mail().await;
    let alice = &env.alice.actor;
    let before = env.events().await.len();
    let invitations = Invitations::new(&deps);
    let made = invitations
        .make(alice, invite(Some("carol@example.com")))
        .await
        .unwrap();
    assert_eq!(made.mail, Some(Mailing::Sent));
    let [letter] = mailer.sent().try_into().unwrap();
    assert_eq!(letter.to.as_str(), "carol@example.com");
    assert_eq!(letter.subject, "ALICE invites you to widgets on yw");
    let link = format!("https://yw.example.com/ui/join#{}", made.secret.expose());
    assert_eq!(
        letter.body,
        format!(
            "ALICE (alice) invites you to the project widgets on yw, as a member.\n\n\
             Open this link to join:\n{link}\n\n\
             It lets one person join, until 1970-01-08 00:00 UTC. Whoever opens it first can use it, \
             so pass it on to nobody.\n\
             If you do not know this project, ignore this mail.\n"
        )
    );
    let told = [
        format!("{made:?}"),
        format!("{letter:?}"),
        format!("{:?}", env.kinds_after(before).await),
    ];
    let secret = made.secret.expose().trim_start_matches("yw_");
    for told in told {
        assert!(!told.contains(secret), "{told}");
    }
    let events = env.kinds_after(before).await;
    let kind = InvitationMade {
        role: PersonRole::Member,
        by: Some(alice.member),
    };
    assert_eq!(events, [EventKind::InvitationMade(kind)]);
}

#[tokio::test]
async fn an_invitation_stands_whatever_became_of_its_mail() {
    let (env, deps, mailer) = with_mail().await;
    let alice = &env.alice.actor;
    let invitations = Invitations::new(&deps);
    for (kind, why) in [
        (SendFailureKind::AddressGone, NotMailed::UnknownAddress),
        (SendFailureKind::Permanent, NotMailed::Refused),
        (SendFailureKind::Transient, NotMailed::Unavailable),
    ] {
        let reason = FailureReason::Refused;
        mailer.refuse(Some(SendFailure { kind, reason }));
        let made = invitations
            .make(alice, invite(Some("carol@example.com")))
            .await
            .unwrap();
        assert_eq!(made.mail, Some(Mailing::NotSent(why)), "{kind:?}");
        let join = JoinProject::new(&deps);
        join.look(made.secret.expose()).await.unwrap();
    }
}

#[tokio::test]
async fn a_server_that_sends_no_mail_makes_an_invitation_for_no_address_only() {
    let env = Env::new().await;
    let alice = &env.alice.actor;
    let invitations = Invitations::new(&env.deps);
    let addressed = invitations.make(alice, invite(Some("carol@example.com")));
    assert_eq!(addressed.await.unwrap_err().code(), "mail_off");
    assert_eq!(invitations.list(alice).await.unwrap(), []);
    let unaddressed = invitations.make(alice, invite(None)).await.unwrap();
    assert_eq!(unaddressed.mail, None);
}

#[tokio::test]
async fn a_project_sends_so_many_by_mail_in_an_hour_and_has_so_many_open() {
    let (env, deps, _mailer) = with_mail().await;
    let alice = &env.alice.actor;
    let invitations = Invitations::new(&deps);
    let by_mail = || invite(Some("carol@example.com"));
    let first = invitations.make(alice, by_mail()).await.unwrap();
    env.advance(Duration::minutes(30));
    for _ in 1..20 {
        invitations.make(alice, by_mail()).await.unwrap();
    }
    let withdrawn = first.invitation.record.id;
    invitations.withdraw(alice, withdrawn).await.unwrap();
    let limited = invitations.make(alice, by_mail()).await.unwrap_err();
    assert_eq!(limited.code(), "invitations_limited");
    env.advance(Duration::minutes(31));
    invitations.make(alice, by_mail()).await.unwrap();

    for _ in 20..50 {
        invitations.make(alice, invite(None)).await.unwrap();
    }
    let full = invitations.make(alice, invite(None)).await.unwrap_err();
    assert_eq!(full.code(), "invitations_full");
}

#[tokio::test]
async fn an_invitation_is_withdrawn_once_and_one_somebody_joined_with_stays_used() {
    let env = Env::new().await;
    let alice = &env.alice.actor;
    let invitations = Invitations::new(&env.deps);
    let made = invitations.make(alice, invite(None)).await.unwrap();
    let before = env.events().await.len();
    let id = made.invitation.record.id;
    for _ in 0..2 {
        let withdrawn = invitations.withdraw(&env.operator(), id).await.unwrap();
        let end = InvitationEnd::Withdrawn { at: env.now() };
        assert_eq!(withdrawn.record.end, Some(end));
    }
    let kind = InvitationWithdrawn { by: None };
    assert_eq!(
        env.kinds_after(before).await,
        [EventKind::InvitationWithdrawn(kind)]
    );

    let taken = invitations.make(alice, invite(None)).await.unwrap();
    let carol = env.joins(taken.secret.expose(), "carol", '1').await;
    let carol = carol.unwrap();
    let late = invitations.withdraw(alice, taken.invitation.record.id);
    let late = late.await.unwrap();
    let used = InvitationEnd::Used {
        at: env.now(),
        member: carol.member.id,
    };
    assert_eq!(late.record.end, Some(used));
    assert_eq!(late.used_by.unwrap().as_str(), "carol");
    let missing = invitations.withdraw(alice, InvitationId(9_999)).await;
    assert_eq!(missing.unwrap_err().code(), "not_found");
}

#[tokio::test]
async fn invitations_are_for_admins() {
    let env = Env::new().await;
    let bob = &env.bob.actor;
    let invitations = Invitations::new(&env.deps);
    let made = invitations.make(&env.alice.actor, invite(None)).await;
    let id = made.unwrap().invitation.record.id;
    let refused = [
        invitations.make(bob, invite(None)).await.map(drop),
        invitations.list(bob).await.map(drop),
        invitations.withdraw(bob, id).await.map(drop),
    ];
    for refused in refused {
        assert_eq!(refused.unwrap_err().code(), "forbidden");
    }
}

/// How an admin loses their say, or the token they had it with.
#[derive(Debug, Clone, Copy)]
enum Loses {
    Removed,
    Demoted,
    Rotated,
    Revoked,
}

impl Loses {
    async fn happens(self, env: &Env, by: &Actor, to: &Actor) {
        let who = Handle::parse("carol").unwrap();
        let deps = &env.deps;
        match self {
            Self::Removed => {
                RemoveMember::new(deps).execute(by, &who).await.unwrap();
            }
            Self::Demoted => {
                let input = ChangeRoleInput {
                    member: who,
                    was: Role::Admin,
                    to: PersonRole::Member,
                };
                ChangeRole::new(deps).execute(by, input).await.unwrap();
            }
            Self::Rotated => {
                RotateToken::new(deps).execute(by, &who).await.unwrap();
            }
            Self::Revoked => {
                let mut tx = deps.store.read().await.unwrap();
                let token = tx.token_by_hash(&to.token).await.unwrap().unwrap();
                drop(tx);
                let prefix = token.record.prefix;
                RevokeToken::new(deps).execute(by, prefix).await.unwrap();
            }
        }
    }
}

#[tokio::test]
async fn nobody_joins_with_a_link_of_an_admin_who_lost_their_say_or_their_token() {
    for loses in [
        Loses::Removed,
        Loses::Demoted,
        Loses::Rotated,
        Loses::Revoked,
    ] {
        let env = Env::new().await;
        let alice = &env.alice.actor;
        let carol = env.signed_in("carol", Role::Admin).await;
        let invitations = Invitations::new(&env.deps);
        let mut hers = Vec::new();
        for _ in 0..2 {
            hers.push(invitations.make(&carol, invite(None)).await.unwrap());
        }
        let others = [
            invitations.make(alice, invite(None)).await.unwrap(),
            invitations
                .make(&env.operator(), invite(None))
                .await
                .unwrap(),
        ];
        loses.happens(&env, alice, &carol).await;
        let join = JoinProject::new(&env.deps);
        for made in &hers {
            let gone = join.look(made.secret.expose()).await.unwrap_err();
            assert_eq!(gone.code(), "invitation_gone", "{loses:?}");
        }
        for made in &others {
            join.look(made.secret.expose()).await.unwrap();
        }
    }
}
