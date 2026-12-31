use yw_app::Actor;
use yw_code_model::publication::Target;

use crate::testing::{CLOSED, Team, announced, base_of, branch, commit, repo};
use crate::{BeginPublication, Catalog, Publish, RepositoryEntry};

async fn catalogue(team: &Team, who: &Actor) -> Vec<RepositoryEntry> {
    let catalogue = Catalog::new(&team.deps).execute(who).await;
    catalogue.unwrap().repositories
}

fn targets(entry: &RepositoryEntry) -> Vec<Target> {
    entry.targets.iter().map(|one| one.target.clone()).collect()
}

#[tokio::test]
async fn a_reader_is_told_what_is_published_and_by_whom() {
    let team = Team::with(CLOSED).await;
    let (begin, publish) = (BeginPublication::new(&team.deps), Publish::new(&team.deps));
    let (alice, widgets) = (&team.alice.actor, repo("widgets"));
    for name in ["main", "next"] {
        let begun = begin.execute(alice, &widgets, announced(branch(name)));
        let id = begun.await.unwrap().id;
        if name == "main" {
            publish.execute(alice, &widgets, id).await.unwrap();
        }
    }
    let told = catalogue(&team, &team.bob.actor).await;
    assert_eq!(told.len(), 1);
    let widgets = &told[0];
    assert_eq!(widgets.repository, repo("widgets"));
    assert_eq!(widgets.branch.name.as_str(), "main");
    let main = &widgets.targets[0];
    assert_eq!(main.generations[0].revision, commit('a'));
    let by = main.moves[0].by.as_ref().unwrap();
    assert_eq!(by.as_str(), "alice");
    let under_way = widgets.publications.iter();
    let under_way: Vec<&Target> = under_way.map(|one| &one.target).collect();
    assert_eq!(under_way, [&branch("next")]);
}

#[tokio::test]
async fn who_publishes_and_does_not_read_is_told_the_default_branch_and_the_pointers_of_their_targets()
 {
    let team = Team::with(CLOSED).await;
    let shelf = team.shelf("gadgets");
    let all = [branch("main"), branch("feature"), base_of("feature")];
    for target in &all {
        team.archive.put(&shelf, target, &commit('a'), None, &[]);
    }
    team.claim(&team.bob, &[("gadgets", "feature")]).await;
    let begin = BeginPublication::new(&team.deps);
    let mut new = announced(branch("main"));
    new.manifest = crate::testing::manifest("gadgets", &commit('b'), false);
    begin
        .execute(&team.alice.actor, &repo("gadgets"), new)
        .await
        .unwrap();

    for (who, known) in [(&team.robot, &all[..]), (&team.bob.actor, &all[1..])] {
        let told = catalogue(&team, who).await;
        let gadgets = told.iter().find(|one| one.repository == repo("gadgets"));
        let gadgets = gadgets.unwrap();
        assert_eq!(targets(gadgets), known);
        assert!(!gadgets.readable);
        // Without it they could not tell at which commit their branch left it.
        assert_eq!(gadgets.branch.name.as_str(), "main");
        assert!(gadgets.publications.is_empty());
        for target in &gadgets.targets {
            assert_eq!(target.pointer.revision, commit('a'));
            assert!(target.generations.is_empty() && target.moves.is_empty());
        }
    }
    let carol = catalogue(&team, &team.carol.actor).await;
    assert!(carol.iter().all(|one| one.repository != repo("gadgets")));
}
