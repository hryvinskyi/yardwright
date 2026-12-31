use time::Duration;

use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::member::{PersonRole, Role};
use yw_domain::project::ProjectName;

use super::*;
use crate::use_cases::testing::{Env, new_member, page_key};
use crate::use_cases::{Authenticate, ChangeRole, ChangeRoleInput, InitProject, InitProjectInput};

fn slug(text: &str) -> ProjectSlug {
    ProjectSlug::parse(text).unwrap()
}

/// The project `gadgets`, asked for from the page this digit names.
fn gadgets(page: char) -> NewProjectInput {
    NewProjectInput {
        slug: slug("gadgets"),
        look: ProjectLook {
            name: Some(ProjectName::parse("Gadgets").unwrap()),
            colour: Colour::Teal,
        },
        key: page_key(page),
    }
}

/// How many projects the server holds.
async fn projects(env: &Env) -> usize {
    let mut tx = env.deps.store.read().await.unwrap();
    tx.project_ids().await.unwrap().len()
}

#[tokio::test]
async fn an_admin_is_the_first_admin_of_the_project_they_make_and_their_own_stays_as_it_is() {
    let env = Env::new().await;
    let before = env.events().await.len();
    let made = NewProject::new(&env.deps)
        .execute(&env.alice.actor, NewProjects::Admins, gadgets('1'))
        .await
        .unwrap();
    assert_eq!(made.project.slug, slug("gadgets"));
    assert_eq!(made.project.look, gadgets('1').look);
    let expected = new_member("alice");
    assert_eq!(
        (made.admin.handle, made.admin.display_name, made.admin.role),
        (expected.handle, expected.display_name, Role::Admin)
    );
    let authenticate = Authenticate::new(&env.deps);
    let actor = authenticate.execute(made.token.expose()).await.unwrap();
    assert_eq!(
        (actor.project, actor.member),
        (made.project.id, made.admin.id)
    );
    assert_ne!(actor.project, env.project);
    assert_eq!(env.events().await.len(), before);
}

#[tokio::test]
async fn a_project_is_made_only_where_admins_may_and_only_by_who_is_one_now() {
    let env = Env::new().await;
    let new = NewProject::new(&env.deps);
    let demoted = env.signed_in("carol", Role::Admin).await;
    let no_admin = ChangeRoleInput {
        member: Handle::parse("carol").unwrap(),
        was: Role::Admin,
        to: PersonRole::Member,
    };
    let change = ChangeRole::new(&env.deps);
    change.execute(&env.alice.actor, no_admin).await.unwrap();
    for (who, allowed, stands_in_the_way) in [
        (&env.alice.actor, NewProjects::Operator, "only the operator"),
        (&env.bob.actor, NewProjects::Admins, "your role"),
        (&demoted, NewProjects::Admins, "your role"),
    ] {
        let refused = new.execute(who, allowed, gadgets('1')).await;
        let refused = refused.unwrap_err();
        assert_eq!(refused.code(), "forbidden", "{who:?}");
        let said = refused.to_string();
        assert!(said.contains(stands_in_the_way), "{who:?}: {said}");
    }
    assert_eq!(projects(&env).await, 1);
}

/// Who asks for the project again, and when.
#[derive(Debug, Clone, Copy)]
enum Again {
    AtOnce,
    TenMinutesLater,
    LaterThanThat,
    FromAnotherPage,
    AsAnotherAdmin,
}

#[tokio::test]
async fn whoever_never_read_the_answer_asks_again_for_a_token_and_makes_no_second_project() {
    for (again, answered) in [
        (Again::AtOnce, true),
        (Again::TenMinutesLater, true),
        (Again::LaterThanThat, false),
        (Again::FromAnotherPage, false),
        (Again::AsAnotherAdmin, false),
    ] {
        let env = Env::new().await;
        let new = NewProject::new(&env.deps);
        let carol = env.signed_in("carol", Role::Admin).await;
        let alice = &env.alice.actor;
        let first = new.execute(alice, NewProjects::Admins, gadgets('1')).await;
        let first = first.unwrap();
        let (mut who, mut page) = (alice, '1');
        match again {
            Again::AtOnce => {}
            Again::TenMinutesLater => env.advance(Duration::minutes(10)),
            Again::LaterThanThat => env.advance(Duration::minutes(10) + Duration::seconds(1)),
            Again::FromAnotherPage => page = '2',
            Again::AsAnotherAdmin => who = &carol,
        }
        let second = new.execute(who, NewProjects::Admins, gadgets(page)).await;
        let authenticate = Authenticate::new(&env.deps);
        let lost = authenticate.execute(first.token.expose()).await;
        if answered {
            let second = second.unwrap();
            assert_eq!(second.project, first.project, "{again:?}");
            assert_eq!(second.admin, first.admin, "{again:?}");
            let actor = authenticate.execute(second.token.expose()).await.unwrap();
            assert_eq!(actor.member, first.admin.id);
            assert!(
                lost.is_err(),
                "{again:?}: the token nobody read works no more"
            );
        } else {
            assert_eq!(second.unwrap_err().code(), "project_exists", "{again:?}");
            assert!(lost.is_ok(), "{again:?}");
        }
        assert_eq!(projects(&env).await, 2, "{again:?}");
    }
}

#[tokio::test]
async fn a_slug_that_a_project_of_the_operator_has_is_taken() {
    let env = Env::new().await;
    let input = InitProjectInput {
        slug: slug("gadgets"),
        admin: new_member("alice"),
    };
    InitProject::new(&env.deps).execute(input).await.unwrap();
    let new = NewProject::new(&env.deps);
    let refused = new
        .execute(&env.alice.actor, NewProjects::Admins, gadgets('1'))
        .await;
    assert_eq!(refused.unwrap_err().code(), "project_exists");
}
