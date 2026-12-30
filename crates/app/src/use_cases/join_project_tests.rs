use time::Duration;

use yw_domain::event::{EventKind, MemberJoined};
use yw_domain::member::{ExternalLogin, Role};

use super::*;
use crate::use_cases::testing::{Env, START, new_member, page_key};
use crate::use_cases::{
    Authenticate, Invitations, InviteInput, MadeInvitation, RemoveMember, RotateToken,
};

/// An invitation of alice's into this role.
async fn invited(env: &Env, role: PersonRole) -> MadeInvitation {
    let input = InviteInput {
        role,
        mail_to: None,
    };
    let invitations = Invitations::new(&env.deps);
    invitations.make(&env.alice.actor, input).await.unwrap()
}

#[tokio::test]
async fn a_link_shows_where_it_leads_and_makes_one_person_a_member() {
    let env = Env::new().await;
    let made = invited(&env, PersonRole::Admin).await;
    let join = JoinProject::new(&env.deps);
    let secret = made.secret.expose();
    for _ in 0..2 {
        let shown = join.look(secret).await.unwrap();
        let expected = ShownInvitation {
            project: ProjectSlug::parse("widgets").unwrap(),
            look: ProjectLook::default(),
            by: Some(Inviter {
                handle: Handle::parse("alice").unwrap(),
                name: DisplayName::parse("ALICE").unwrap(),
            }),
            role: PersonRole::Admin,
            expires_at: START + Duration::days(7),
        };
        assert_eq!(shown, expected);
    }
    let before = env.events().await.len();
    let carol = env.joins(secret, "carol", '1').await.unwrap();
    let actor = Authenticate::new(&env.deps)
        .execute(carol.token.expose())
        .await
        .unwrap();
    assert_eq!((actor.member, actor.role), (carol.member.id, Role::Admin));
    let kind = MemberJoined {
        member: carol.member.id,
        role: Role::Admin,
        invited_by: Some(env.alice.actor.member),
    };
    assert_eq!(
        env.kinds_after(before).await,
        [EventKind::MemberJoined(kind)]
    );
    let second = env.joins(secret, "dave", '2').await.unwrap_err();
    assert_eq!(second.code(), "invitation_gone");
}

#[tokio::test]
async fn every_link_that_lets_nobody_join_is_refused_alike() {
    let env = Env::new().await;
    let used = invited(&env, PersonRole::Member).await;
    let joined = env.joins(used.secret.expose(), "carol", '1').await;
    joined.unwrap();
    let expired = invited(&env, PersonRole::Member).await;
    env.advance(Duration::days(7));
    let withdrawn = invited(&env, PersonRole::Member).await;
    Invitations::new(&env.deps)
        .withdraw(&env.alice.actor, withdrawn.invitation.record.id)
        .await
        .unwrap();
    let unknown = page_key('u');
    let dead = [
        "nope",
        unknown.expose(),
        used.secret.expose(),
        expired.secret.expose(),
        withdrawn.secret.expose(),
    ];
    env.move_away(None).await;
    let join = JoinProject::new(&env.deps);
    for secret in dead {
        let refused = [
            join.look(secret).await.unwrap_err(),
            env.joins(secret, "dave", '2').await.unwrap_err(),
        ];
        for refused in refused {
            assert_eq!(refused.code(), "invitation_gone", "{secret}");
        }
    }
}

#[tokio::test]
async fn whoever_has_a_link_that_works_is_told_that_the_project_moved() {
    let env = Env::new().await;
    let made = invited(&env, PersonRole::Member).await;
    env.move_away(Some("https://yw.example.com")).await;
    let join = JoinProject::new(&env.deps);
    let secret = made.secret.expose();
    let refused = [
        join.look(secret).await.unwrap_err(),
        env.joins(secret, "carol", '1').await.unwrap_err(),
    ];
    for refused in refused {
        assert_eq!(refused.code(), "project_moved");
    }
}

/// What happens between a join whose answer was lost and the same request sent again.
#[derive(Debug, Clone, Copy)]
enum Meanwhile {
    Nothing,
    TenMinutes,
    MoreThanTenMinutes,
    AnotherPage,
    Removed,
    Rotated,
}

#[tokio::test]
async fn a_join_whose_answer_was_lost_is_sent_again_for_a_token_that_works() {
    use Meanwhile::{AnotherPage, MoreThanTenMinutes, Nothing, Removed, Rotated, TenMinutes};
    for (meanwhile, answered) in [
        (Nothing, true),
        (TenMinutes, true),
        (MoreThanTenMinutes, false),
        (AnotherPage, false),
        (Removed, false),
        (Rotated, false),
    ] {
        let env = Env::new().await;
        let made = invited(&env, PersonRole::Member).await;
        let secret = made.secret.expose();
        let carol = env.joins(secret, "carol", '1').await.unwrap();
        let who = Handle::parse("carol").unwrap();
        let alice = &env.alice.actor;
        let mut page = '1';
        match meanwhile {
            Nothing => {}
            TenMinutes => env.advance(Duration::minutes(10)),
            MoreThanTenMinutes => {
                env.advance(Duration::minutes(10) + Duration::nanoseconds(1));
            }
            AnotherPage => page = '2',
            Removed => {
                let remove = RemoveMember::new(&env.deps);
                remove.execute(alice, &who).await.unwrap();
            }
            Rotated => {
                let rotate = RotateToken::new(&env.deps);
                rotate.execute(alice, &who).await.unwrap();
            }
        }
        let before = env.events().await.len();
        for _ in 0..2 {
            let again = env.joins(secret, "carol", page).await;
            if !answered {
                let refused = again.unwrap_err();
                assert_eq!(refused.code(), "invitation_gone", "{meanwhile:?}");
                continue;
            }
            let again = again.unwrap();
            assert_eq!(again.member.id, carol.member.id);
            let authenticate = Authenticate::new(&env.deps);
            let actor = authenticate.execute(again.token.expose()).await.unwrap();
            assert_eq!(actor.member, carol.member.id);
            let lost = authenticate.execute(carol.token.expose()).await;
            assert_eq!(lost.unwrap_err().code(), "unauthorized");
        }
        assert_eq!(env.events().await.len(), before, "nobody joins twice");
    }
}

#[tokio::test]
async fn a_name_that_is_taken_leaves_the_link_working() {
    let env = Env::new().await;
    let login = |text: &str| Some(ExternalLogin::parse(text).unwrap());
    let known = |handle: &str, text: &str| NewMember {
        external_login: login(text),
        ..new_member(handle)
    };
    let first = invited(&env, PersonRole::Member).await;
    let join = JoinProject::new(&env.deps);
    let carol = JoinInput {
        member: known("carol", "octo-carol"),
        key: page_key('1'),
    };
    join.join(first.secret.expose(), carol).await.unwrap();

    let made = invited(&env, PersonRole::Member).await;
    let secret = made.secret.expose();
    for (member, code) in [
        (new_member("carol"), "handle_taken"),
        (known("dave", "Octo-Carol"), "login_taken"),
    ] {
        let input = JoinInput {
            member,
            key: page_key('2'),
        };
        let refused = join.join(secret, input).await.unwrap_err();
        assert_eq!(refused.code(), code);
    }
    let remove = RemoveMember::new(&env.deps);
    let who = Handle::parse("carol").unwrap();
    remove.execute(&env.alice.actor, &who).await.unwrap();
    let dave = JoinInput {
        member: known("dave", "octo-carol"),
        key: page_key('2'),
    };
    join.join(secret, dave).await.unwrap();
}
