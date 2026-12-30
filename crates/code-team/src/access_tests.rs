use time::Duration;

use yw_app::Actor;
use yw_code_model::names::RepositoryId;

use crate::access::CodeAccess;
use crate::project::ProjectView;
use crate::testing::{CLOSED, TRUNK, Team, base_of, branch, repo};

async fn access(team: &Team, who: &Actor) -> CodeAccess {
    let view = ProjectView::now(&team.deps, who.project).await.unwrap();
    view.access(who.member).unwrap()
}

#[tokio::test]
async fn a_member_publishes_the_branch_of_their_live_claim_and_admin_and_importer_everything() {
    let team = Team::with(TRUNK).await;
    team.claim(&team.bob, &[("widgets", "feature")]).await;
    // Whoever works on the default branch itself does not publish it for the team by that.
    let on_the_default = [("widgets", "main"), ("gadgets", "trunk")];
    team.claim(&team.carol, &on_the_default).await;
    let targets = [
        branch("feature"),
        base_of("feature"),
        branch("main"),
        base_of("main"),
        branch("other"),
    ];
    for (who, may) in [
        (&team.alice.actor, [true; 5]),
        (&team.robot, [true; 5]),
        (&team.bob.actor, [true, true, false, false, false]),
        (&team.carol.actor, [false; 5]),
    ] {
        let access = access(&team, who).await;
        let told = targets
            .each_ref()
            .map(|target| access.publishes(&repo("widgets"), target));
        assert_eq!(told, may, "{who:?}");
    }
    let bob = access(&team, &team.bob.actor).await;
    assert!(!bob.publishes(&repo("gadgets"), &branch("feature")));
    let carol = access(&team, &team.carol.actor).await;
    assert!(!carol.publishes(&repo("gadgets"), &branch("trunk")));
    let alice = access(&team, &team.alice.actor).await;
    assert!(!alice.publishes(&repo("gizmos"), &branch("main")));

    team.advance(Duration::hours(25));
    let stale = access(&team, &team.bob.actor).await;
    assert!(!stale.publishes(&repo("widgets"), &branch("feature")));
}

#[tokio::test]
async fn a_repository_that_names_its_readers_is_closed_to_everybody_else_admins_included() {
    let team = Team::with(CLOSED).await;
    let reads = async |who: &Actor| {
        let access = access(&team, who).await;
        let scope = access.scope();
        let known = |id: &str| scope.reads(&RepositoryId::parse(id).unwrap());
        assert!(!known("gizmos"));
        (known("gadgets"), known("widgets"), scope.is_restricted())
    };
    assert_eq!(reads(&team.alice.actor).await, (true, true, false));
    for other in [&team.bob.actor, &team.robot] {
        assert_eq!(reads(other).await, (false, true, true), "{other:?}");
    }

    let only_bob = CLOSED.replace("alice", "bob");
    team.store_settings(&only_bob).await;
    assert_eq!(reads(&team.alice.actor).await, (false, true, true));
    assert_eq!(reads(&team.bob.actor).await, (true, true, false));
}
