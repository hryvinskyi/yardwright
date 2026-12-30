use yw_domain::event::{EventKind, MemberRoleChanged};
use yw_domain::invitation::InvitationEnd;

use super::*;
use crate::actor::Actor;
use crate::use_cases::testing::{Env, document, new_member};
use crate::use_cases::{
    ApplySettings, CreateMember, CreateMemberInput, Invitations, InviteInput, RemoveMember,
};

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

/// `who`, who was seen as an admin, is to be a member.
fn no_admin(who: &str) -> ChangeRoleInput {
    ChangeRoleInput {
        member: handle(who),
        was: Role::Admin,
        to: PersonRole::Member,
    }
}

async fn role_of(env: &Env, who: &Actor) -> Role {
    let mut tx = env.deps.store.read().await.unwrap();
    let member = tx.member(env.project, who.member).await.unwrap();
    member.unwrap().role
}

#[tokio::test]
async fn the_only_admin_stays_one_whoever_asks() {
    let env = Env::new().await;
    let alice = &env.alice.actor;
    let change = ChangeRole::new(&env.deps);
    let remove = RemoveMember::new(&env.deps);
    let before = env.events().await.len();
    let itself = change.execute(alice, no_admin("alice")).await.unwrap_err();
    let operator = env.operator();
    let by_operator = change.execute(&operator, no_admin("alice")).await;
    let removed = remove.execute(&operator, &handle("alice")).await;
    let removed = removed.unwrap_err();
    for refused in [&itself, &by_operator.unwrap_err(), &removed] {
        assert_eq!(refused.code(), "last_admin");
    }
    assert!(
        removed.to_string().contains(
            "yw-server admin member add <handle> --project <project> --name <name> --role admin"
        ),
        "{removed}"
    );
    assert_eq!(role_of(&env, alice).await, Role::Admin);
    assert_eq!(env.events().await.len(), before);

    let carol = env.signed_in("carol", Role::Admin).await;
    remove.execute(&carol, &handle("alice")).await.unwrap();
    let left = change.execute(&carol, no_admin("carol")).await;
    assert_eq!(
        left.unwrap_err().code(),
        "last_admin",
        "an admin who left counts for nobody"
    );
}

#[tokio::test]
async fn an_admin_gives_up_their_role_with_the_invitations_only_an_admin_makes() {
    let env = Env::new().await;
    let alice = &env.alice.actor;
    let change = ChangeRole::new(&env.deps);
    let to_admin = ChangeRoleInput {
        member: handle("bob"),
        was: Role::Member,
        to: PersonRole::Admin,
    };
    let before = env.events().await.len();
    let made = change.execute(alice, to_admin.clone()).await.unwrap();
    assert_eq!(made.member.role, Role::Admin);
    assert_eq!(role_of(&env, &env.bob.actor).await, Role::Admin);
    let again = ChangeRoleInput {
        was: Role::Admin,
        ..to_admin
    };
    change.execute(alice, again).await.unwrap();

    let invitations = Invitations::new(&env.deps);
    let invite = InviteInput {
        role: PersonRole::Member,
        mail_to: None,
    };
    invitations.make(alice, invite).await.unwrap();
    let given_up = change.execute(alice, no_admin("alice")).await.unwrap();
    assert_eq!(given_up.member.role, Role::Member);
    assert_eq!(given_up.invitations_withdrawn, 1);
    let left = invitations.list(&env.operator()).await.unwrap();
    assert!(matches!(
        left[0].record.end,
        Some(InvitationEnd::Withdrawn { .. })
    ));
    let changed = |member: &Actor, from, to| {
        EventKind::MemberRoleChanged(MemberRoleChanged {
            member: member.member,
            from,
            to,
            by: Some(alice.member),
        })
    };
    let mut kinds = env.kinds_after(before).await;
    kinds.retain(|kind| matches!(kind, EventKind::MemberRoleChanged(_)));
    assert_eq!(
        kinds,
        [
            changed(&env.bob.actor, PersonRole::Member, PersonRole::Admin),
            changed(alice, PersonRole::Admin, PersonRole::Member),
        ],
        "a role they have already changes nothing"
    );
}

#[tokio::test]
async fn a_request_signed_in_as_an_admin_does_nothing_once_they_are_none() {
    let env = Env::new().await;
    let carol = env.signed_in("carol", Role::Admin).await;
    let change = ChangeRole::new(&env.deps);
    let alice = &env.alice.actor;
    change.execute(&carol, no_admin("alice")).await.unwrap();
    let before = env.events().await.len();

    let add = CreateMemberInput {
        member: new_member("dave"),
        role: Role::Admin,
    };
    let refused = [
        CreateMember::new(&env.deps)
            .execute(alice, add)
            .await
            .map(drop),
        ApplySettings::new(&env.deps)
            .execute(alice, document("{}"))
            .await
            .map(drop),
    ];
    for refused in refused {
        assert_eq!(refused.unwrap_err().code(), "forbidden");
    }
    assert_eq!(env.events().await.len(), before);
}
