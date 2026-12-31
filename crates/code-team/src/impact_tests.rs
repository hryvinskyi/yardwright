use time::Duration;

use yw_code_model::digest::Digest;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::RelativePath;
use yw_domain::ids::ItemId;

use crate::testing::graphs::Files;
use crate::testing::{OPEN, Person, TRUNK, Team, base_of, commit, named, repo};
use crate::{
    At, Before, BranchImpact, CodeError, ExploreAsk, ExploreTeam, Ground, ImpactAsk,
    ImpactOfBranches, MOST_BYTES, RelatedItem,
};

const BEFORE: Files = &[
    ("src/bill.rs", "fn bill { src/total#total }"),
    ("src/cart.rs", "fn checkout { src/total#total }"),
    ("src/total.rs", "fn total { 1 }"),
];

const AFTER: Files = &[
    ("src/bill.rs", "fn bill { src/total#total }"),
    ("src/cart.rs", "fn checkout { src/total#total }"),
    ("src/total.rs", "fn total { 2 }"),
];

fn of(name: &str) -> ImpactAsk {
    ImpactAsk {
        repository: repo("widgets"),
        branch: named(name),
        revision: None,
        base: None,
        across: None,
        depth: 2,
        limit: 50,
        bytes: MOST_BYTES,
        more: None,
    }
}

async fn impact(team: &Team, who: &Person, ask: ImpactAsk) -> Result<BranchImpact, CodeError> {
    ImpactOfBranches::new(&team.deps)
        .execute(&who.actor, ask)
        .await
}

/// The snapshot that a branch was compared with.
fn compared(told: &BranchImpact) -> Digest {
    match &told.before {
        Before::Compared { version } => version.snapshot,
        before @ (Before::Missing(_) | Before::DefaultBranch) => {
            panic!("nothing to compare with: {before:?}")
        }
    }
}

#[tokio::test]
async fn a_branch_is_compared_with_the_revision_it_names_wherever_that_was_published() {
    let team = Team::with(OPEN).await;
    let (bob, shelf) = (&team.bob, team.shelf("widgets"));
    let base = commit('b');
    let put = |target, digit| {
        team.archive
            .put(&shelf, &target, &commit(digit), None, BEFORE)
    };
    team.put("widgets", "main", 'a', BEFORE);
    team.put_over("feature", 'f', 'b', AFTER);

    // The base of another branch says nothing of this one, and the newest main is not the base.
    put(base_of("other"), 'b');
    let told = impact(&team, bob, of("feature")).await.unwrap();
    let Before::Missing(missing) = told.before else {
        panic!("compared with something");
    };
    assert_eq!(missing.revision.as_ref(), Some(&base));
    assert_eq!(missing.gap.reason, GapReason::NoSnapshot);
    let command = missing.command.as_deref();
    assert_eq!(command, Some("yw code publish --target feature"));
    assert!(told.impact.is_none() && told.related.is_none());
    let explored = ExploreTeam::new(&team.deps)
        .execute(
            &bob.actor,
            ExploreAsk {
                repository: repo("widgets"),
                at: At::Branch(named("feature")),
                question: "`total`".to_owned(),
                across: None,
                depth: 1,
                limit: 50,
                bytes: MOST_BYTES,
                more: None,
            },
        )
        .await;
    assert_eq!(explored.unwrap().answer.actual, told.actual);

    let elsewhere = team.put("widgets", "older", 'b', BEFORE);
    let told = impact(&team, bob, of("feature")).await.unwrap();
    assert_eq!(compared(&told), elsewhere);
    let own = put(base_of("feature"), 'b');
    let told = impact(&team, bob, of("feature")).await.unwrap();
    assert_eq!(compared(&told), own);
    let on_main = team.put("widgets", "main", 'b', BEFORE);
    let told = impact(&team, bob, of("feature")).await.unwrap();
    assert_eq!(compared(&told), on_main);
    let changes = told.impact.unwrap().result.changes;
    let changed: Vec<Option<RelativePath>> = changes
        .into_iter()
        .map(|change| change.after.map(|after| after.path))
        .collect();
    assert_eq!(changed, [RelativePath::parse("src/total.rs").ok()]);

    let asked = ImpactAsk {
        base: Some(commit('c')),
        ..of("feature")
    };
    let told = impact(&team, bob, asked).await.unwrap();
    let Before::Missing(missing) = told.before else {
        panic!("compared with something");
    };
    assert_eq!(
        (missing.revision, missing.command),
        (Some(commit('c')), None)
    );
    let unknown = impact(&team, bob, of("nothing")).await.unwrap_err();
    assert_eq!(unknown.code(), "no_snapshot");
}

#[tokio::test]
async fn an_older_revision_of_a_branch_is_compared_with_the_base_it_was_published_with() {
    let team = Team::with(OPEN).await;
    let bob = &team.bob;
    let at = |digit| ImpactAsk {
        revision: Some(commit(digit)),
        ..of("feature")
    };
    let first = team.put("widgets", "main", 'a', BEFORE);
    team.put("widgets", "main", 'b', AFTER);
    let older = team.put_over("feature", 'e', 'a', AFTER);
    let newer = team.put_over("feature", 'f', 'b', BEFORE);
    team.put_over("other", 'd', 'a', AFTER);

    let told = impact(&team, bob, at('e')).await.unwrap();
    assert_eq!((told.actual.snapshot, compared(&told)), (older, first));
    let told = impact(&team, bob, of("feature")).await.unwrap();
    assert_eq!(told.actual.snapshot, newer);

    // What is published on another branch is no revision of this one.
    let elsewhere = impact(&team, bob, at('d')).await.unwrap_err();
    assert!(matches!(elsewhere, CodeError::NoRevision(revision) if revision == commit('d')));

    // Publishing the branch again would not publish the base of a revision it has left behind.
    team.put_over("behind", 'e', 'c', AFTER);
    team.put_over("behind", 'f', 'c', AFTER);
    let command = |told: BranchImpact| match told.before {
        Before::Missing(missing) => missing.command,
        before @ (Before::Compared { .. } | Before::DefaultBranch) => panic!("{before:?}"),
    };
    let behind = |digit| ImpactAsk {
        revision: Some(commit(digit)),
        ..of("behind")
    };
    let old = impact(&team, bob, behind('e')).await.unwrap();
    let new = impact(&team, bob, behind('f')).await.unwrap();
    assert_eq!(command(old), None);
    assert_eq!(
        command(new).as_deref(),
        Some("yw code publish --target behind")
    );
}

#[tokio::test]
async fn the_command_for_a_missing_base_can_be_given_to_a_shell_as_it_is() {
    let team = Team::with(OPEN).await;
    team.put_over("it's;odd", 'f', 'b', AFTER);
    let told = impact(&team, &team.bob, of("it's;odd")).await.unwrap();
    let Before::Missing(missing) = told.before else {
        panic!("compared with something");
    };
    let command = missing.command.as_deref();
    let quoted = r"yw code publish --target 'it'\''s;odd'";
    assert_eq!(command, Some(quoted));
}

#[tokio::test]
async fn no_command_is_given_that_would_publish_the_default_branch_again_for_a_base_it_never_has() {
    let team = Team::with(TRUNK).await;
    let mut commands = Vec::new();
    for name in ["trunk", "main"] {
        team.put("gadgets", name, 'a', BEFORE);
        let ask = ImpactAsk {
            repository: repo("gadgets"),
            ..of(name)
        };
        let told = impact(&team, &team.bob, ask).await.unwrap();
        assert!(told.impact.is_none() && told.related.is_none(), "{name}");
        let before = serde_json::to_value(&told.before).unwrap();
        assert_eq!(
            before["state"] == "default_branch",
            name == "trunk",
            "{before}"
        );
        commands.push(before["command"].as_str().map(str::to_owned));
    }
    // `main` is a branch like any other where `trunk` is the default one.
    let other = "yw code publish --target main".to_owned();
    assert_eq!(commands, [None, Some(other)]);
}

#[tokio::test]
async fn what_a_branch_reaches_goes_on_over_the_two_states_it_began_with() {
    let team = Team::with(OPEN).await;
    let before = team.put("widgets", "main", 'a', BEFORE);
    let after = team.put_over("feature", 'f', 'a', AFTER);
    let one = ImpactAsk {
        limit: 1,
        ..of("feature")
    };
    let first = impact(&team, &team.bob, one.clone()).await.unwrap();
    let more = first.impact.unwrap().more;
    assert!(more.is_some());

    team.put("widgets", "main", 'a', AFTER);
    team.put_over("feature", 'e', 'a', BEFORE);
    team.advance(Duration::minutes(1));
    let going_on = ImpactAsk { more, ..one };
    let second = impact(&team, &team.bob, going_on.clone()).await.unwrap();
    assert_eq!(compared(&second), before);
    assert_eq!(second.actual.snapshot, after);
    for snapshot in [before, after] {
        assert_eq!(team.archive.lent_until(snapshot), Some(16 * 60));
    }
    team.archive.drop_snapshot(before);
    let expired = impact(&team, &team.bob, going_on).await.unwrap_err();
    assert_eq!(expired.code(), "view_expired");
}

/// Two repositories, one of which only alice reads and which reads what `widgets` agrees on.
const AGREED: &str = r#"{"repos":[
    {"id":"gadgets","remote":"example.com/acme/gadgets","code":{"readers":["alice"]},
     "areas":[{"name":"app","paths":["app/**"]}]},
    {"id":"widgets","remote":"example.com/acme/widgets",
     "areas":[{"name":"report","paths":["report/**"]},{"name":"totals","paths":["src/**"]}],
     "area_deps":{"report":["totals"]},
     "contracts":[{"paths":["src/total.rs","schema/**"],"consumers":["gadgets:*"]}]}]}"#;

/// An item with its branch, its repository, and the places it shares.
type Told<'a> = (u64, &'a str, Option<&'a str>, Vec<(Ground, &'a str)>);

fn told(items: &[RelatedItem]) -> Vec<Told<'_>> {
    let items = items.iter();
    items
        .map(|related| {
            let shared = related.shared.iter();
            (
                related.item.get(),
                related.branch.as_str(),
                related.repository.as_ref().map(|repo| repo.as_str()),
                shared
                    .map(|shared| (shared.ground, shared.path.path.as_str()))
                    .collect(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_work_of_others_is_named_with_the_place_it_shares_and_the_ground_for_it() {
    let team = Team::with(AGREED).await;
    team.put("widgets", "main", 'a', BEFORE);
    team.put_over("feature", 'f', 'a', AFTER);
    let own = team.claim(&team.bob, &[("widgets", "feature")]).await;
    team.footprint(own, ("widgets", "feature"), &["src/total.rs"], true)
        .await;
    let nothing = impact(&team, &team.bob, of("feature")).await.unwrap();
    let nothing = nothing.related.unwrap();
    assert_eq!((nothing.items, nothing.not_compared), (vec![], 0));

    let carol = &team.carol;
    let mut others = Vec::new();
    for (repository, name, path, is_whole) in [
        ("widgets", "same", "src/total.rs", true),
        ("widgets", "uses", "src/cart.rs", true),
        ("widgets", "agrees", "schema/totals.sql", true),
        ("widgets", "relies", "report/sum.rs", true),
        ("gadgets", "draws", "app/view.rs", true),
        ("gadgets", "reads", "notes.txt", true),
        ("widgets", "apart", "docs/readme.md", true),
        ("widgets", "large", "docs/pages.md", false),
    ] {
        let item = team.claim(carol, &[(repository, name)]).await;
        team.footprint(item, (repository, name), &[path], is_whole)
            .await;
        others.push(item.get());
    }
    let unknown = team.claim(carol, &[("widgets", "unknown")]).await;
    let [same, uses, agrees, relies, draws, reads, _, _] = others[..] else {
        panic!("{others:?}");
    };
    let related = impact(&team, &team.bob, of("feature")).await.unwrap();
    let related = related.related.unwrap();
    let (total, cart) = ("src/total.rs", "src/cart.rs");
    let widgets = Some("widgets");
    assert_eq!(
        told(&related.items),
        [
            (
                same,
                "same",
                widgets,
                vec![(Ground::Declaration, total), (Ground::Contract, total)]
            ),
            (uses, "uses", widgets, vec![(Ground::Consumer, cart)]),
            (agrees, "agrees", widgets, vec![(Ground::Contract, total)]),
            (relies, "relies", widgets, vec![(Ground::Contract, total)]),
            // bob does not read `gadgets`, and is told of its items as the board tells them.
            (draws, "draws", None, vec![(Ground::Contract, total)]),
            (reads, "reads", None, vec![(Ground::Contract, total)]),
        ]
    );
    // Of one claim nothing is known, and of another one not everything.
    assert_eq!((related.not_compared, related.left_out), (2, 0));

    team.release(carol, unknown).await;
    team.advance(Duration::hours(25));
    let later = impact(&team, &team.bob, of("feature")).await.unwrap();
    let later = later.related.unwrap();
    assert_eq!((later.items, later.not_compared), (vec![], 0));
}

#[tokio::test]
async fn of_many_items_and_places_the_first_are_told_and_how_many_more_there_are() {
    let team = Team::with(OPEN).await;
    let names: Vec<String> = (10..31).map(|number| format!("src/f{number}.rs")).collect();
    let state = |text: &'static str| -> Files {
        let files = names.iter();
        let files = files.map(|name| (&*String::leak(name.clone()), text));
        Vec::leak(files.collect())
    };
    team.put("widgets", "main", 'a', state("fn total { 1 }"));
    team.put_over("feature", 'f', 'a', state("fn total { 2 }"));
    let paths: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut claimed = Vec::new();
    for number in 0..51 {
        let name = format!("other-{number}");
        let item = team.claim(&team.carol, &[("widgets", &name)]).await;
        let changed = if number == 0 {
            &paths[..]
        } else {
            &paths[..20]
        };
        team.footprint(item, ("widgets", &name), changed, true)
            .await;
        claimed.push(item);
    }

    let related = impact(&team, &team.bob, of("feature")).await.unwrap();
    let related = related.related.unwrap();
    let places = |related: &RelatedItem| (related.shared.len(), related.more_shared);
    let places: Vec<(usize, usize)> = related.items.iter().map(places).take(2).collect();
    let items: Vec<ItemId> = related.items.iter().map(|related| related.item).collect();
    assert_eq!(
        (&places[..], related.left_out, &items[..]),
        (&[(20, 1), (20, 0)][..], 1, &claimed[..50])
    );
}
