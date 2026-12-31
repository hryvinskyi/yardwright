use std::collections::BTreeMap;

use time::Duration;

use yw_app::Actor;
use yw_app::ports::DefaultBranch as ForgeBranch;
use yw_code_engine::EngineError;
use yw_code_model::answer::{Continuation, Exploration, Requested, TextOrigin};
use yw_code_model::digest::Digest;
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::place::Place;
use yw_code_model::publication::Pointer;
use yw_domain::tracker::TrackerRepo;

use crate::testing::graphs::Files;
use crate::testing::programs::path;
use crate::testing::{CLOSED, OPEN, Team, base_of, branch, commit, named, repo};
use crate::{
    At, BranchGround, CodeError, ExploreAsk, ExploreTeam, GoBack, MOST_BYTES, TeamAnswer, TypeAsk,
    TypeInTeam,
};

const TOTALS: Files = &[
    ("src/bill.rs", "fn bill { src/total#total }"),
    ("src/cart.rs", "fn checkout { src/total#total }"),
    ("src/total.rs", "fn total { 1 }"),
];

fn asks(at: At) -> ExploreAsk {
    ExploreAsk {
        repository: repo("widgets"),
        at,
        question: "`total`".to_owned(),
        across: None,
        depth: 2,
        limit: 50,
        bytes: MOST_BYTES,
        more: None,
    }
}

fn everywhere() -> ExploreAsk {
    ExploreAsk {
        across: Some(BTreeMap::new()),
        ..asks(At::Default)
    }
}

type Told = Result<TeamAnswer<Exploration>, CodeError>;

async fn explore(team: &Team, who: &Actor, ask: ExploreAsk) -> Told {
    ExploreTeam::new(&team.deps).execute(who, ask).await
}

/// The code of a refusal, with its text.
fn refusal(told: Told) -> (&'static str, String) {
    let refused = told.unwrap_err();
    (refused.code(), refused.to_string())
}

#[tokio::test]
async fn after_going_back_questions_are_answered_from_the_generation_before() {
    let team = Team::with(OPEN).await;
    let (good, bad) = (
        team.put("widgets", "main", 'a', TOTALS),
        team.put("widgets", "main", 'b', &[]),
    );
    let answered_from = async || {
        let told = explore(&team, &team.bob.actor, asks(At::Default)).await;
        told.unwrap().answer.actual.snapshot
    };
    assert_eq!(answered_from().await, bad);

    let pointer = Pointer {
        generation: 2,
        moved: 2,
        revision: commit('b'),
    };
    let go_back = async |who: &Actor| {
        let go_back = GoBack::new(&team.deps);
        let (widgets, main) = (repo("widgets"), branch("main"));
        go_back
            .execute(who, &widgets, main, pointer.clone(), 1)
            .await
    };
    let refused = go_back(&team.bob.actor).await.unwrap_err();
    assert_eq!(refused.code(), "forbidden");
    assert_eq!(answered_from().await, bad);
    let now = go_back(&team.alice.actor).await.unwrap();
    assert_eq!((now.generation, now.revision), (1, commit('a')));
    assert_eq!(answered_from().await, good);
}

#[tokio::test]
async fn a_question_without_a_place_is_about_the_default_branch_and_says_what_names_it() {
    let team = Team::with(OPEN).await;
    for name in ["main", "trunk", "dev"] {
        team.put("widgets", name, 'a', TOTALS);
    }
    let told = async || {
        let told = explore(&team, &team.bob.actor, asks(At::Default))
            .await
            .unwrap();
        let branch = told.branch.unwrap();
        assert_eq!(
            told.answer.requested,
            Requested::Text(branch.name.to_string())
        );
        (branch.name, branch.ground)
    };
    assert_eq!(told().await, (named("main"), BranchGround::Assumed));

    let tracked = r#"{"repos":[{"id":"widgets","remote":"https://github.com/acme/widgets"}],
        "tracker":{"kind":"github",
            "board":{"owner":"acme","number":3,"owner_type":"organization"},
            "repos":["acme/widgets"],"default_repo":"acme/widgets","reader":"alice"}}"#;
    team.store_settings(tracked).await;
    let mut tx = team.app.store.begin().await.unwrap();
    let known = ForgeBranch {
        name: named("trunk"),
        etag: None,
    };
    let on_the_forge = TrackerRepo::parse("acme/widgets").unwrap();
    tx.put_forge_default_branch(team.project, &on_the_forge, &known)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(told().await, (named("trunk"), BranchGround::Forge));

    let settled = tracked.replace("widgets\"}]", "widgets\",\"code\":{\"branch\":\"dev\"}}]");
    team.store_settings(&settled).await;
    assert_eq!(told().await, (named("dev"), BranchGround::Settings));
}

#[tokio::test]
async fn a_branch_or_a_revision_is_asked_and_a_base_is_no_answer_for_it() {
    let team = Team::with(OPEN).await;
    team.put("widgets", "main", 'a', TOTALS);
    let old = team.put("widgets", "feature", 'b', TOTALS);
    let new = team.put("widgets", "feature", 'c', TOTALS);
    let shelf = team.shelf("widgets");
    team.archive
        .put(&shelf, &base_of("feature"), &commit('d'), None, TOTALS);
    let answered = async |at| {
        let told = explore(&team, &team.bob.actor, asks(at)).await;
        told.map(|told| (told.branch, told.answer.actual.snapshot))
    };
    let branch = answered(At::Branch(named("feature"))).await.unwrap();
    assert_eq!(branch, (None, new));
    let revision = answered(At::Revision(commit('b'))).await.unwrap();
    assert_eq!(revision, (None, old));
    for at in [At::Branch(named("other")), At::Revision(commit('d'))] {
        assert_eq!(answered(at).await.unwrap_err().code(), "no_snapshot");
    }
}

#[tokio::test]
async fn a_repository_closed_to_the_caller_is_told_as_one_that_does_not_exist() {
    let team = Team::with(CLOSED).await;
    team.put("gadgets", "main", 'a', TOTALS);
    team.put("widgets", "main", 'a', TOTALS);
    let bob = &team.bob.actor;
    let home = |id: &str| ExploreAsk {
        repository: repo(id),
        ..asks(At::Default)
    };
    let closed = refusal(explore(&team, bob, home("gadgets")).await);
    assert_eq!(closed.0, "not_found");
    assert_eq!(closed, refusal(explore(&team, bob, home("gizmos")).await));

    let beside = async |who: &Actor, ask| {
        let answer = explore(&team, who, ask).await.unwrap().answer;
        let gaps = answer.gaps().iter();
        let missing = gaps.filter(|gap| gap.reason == GapReason::NoSnapshot);
        let missing: Vec<String> = missing
            .map(|gap| gap.repository.as_ref().unwrap().to_string())
            .collect();
        (answer.also.len(), missing, answer.restricted)
    };
    let naming = |id: &str| ExploreAsk {
        across: Some(BTreeMap::from([(repo(id), commit('a'))])),
        ..asks(At::Default)
    };
    let alice = &team.alice.actor;
    assert_eq!(beside(alice, everywhere()).await, (1, vec![], false));
    // Of what nobody named, only that something is closed is said.
    assert_eq!(beside(bob, everywhere()).await, (0, vec![], true));
    for id in ["gadgets", "gizmos"] {
        let told = beside(bob, naming(id)).await;
        assert_eq!(told, (0, vec![id.to_owned()], true));
    }
}

#[tokio::test]
async fn other_repositories_are_read_at_their_default_branch_or_at_the_revision_that_is_named() {
    let team = Team::with(OPEN).await;
    team.put("widgets", "main", 'a', TOTALS);
    let without = explore(&team, &team.bob.actor, everywhere()).await.unwrap();
    let missing = without.answer.gaps()[0].clone();
    assert_eq!(missing.reason, GapReason::NoSnapshot);
    assert_eq!(missing.repository.unwrap().as_str(), "gadgets");

    let old = team.put("gadgets", "main", 'a', TOTALS);
    let new = team.put("gadgets", "main", 'b', TOTALS);
    let also = async |ask| {
        let told = explore(&team, &team.bob.actor, ask).await.unwrap();
        let also = told.answer.also.into_iter();
        also.map(|version| version.snapshot)
            .collect::<Vec<Digest>>()
    };
    assert_eq!(also(asks(At::Default)).await, []);
    assert_eq!(also(everywhere()).await, [new]);
    let at_a_revision = ExploreAsk {
        across: Some(BTreeMap::from([(repo("gadgets"), commit('a'))])),
        ..asks(At::Default)
    };
    assert_eq!(also(at_a_revision).await, [old]);
}

#[tokio::test]
async fn the_repository_that_is_asked_is_not_named_again_among_the_others() {
    let team = Team::with(OPEN).await;
    team.put("widgets", "main", 'a', TOTALS);
    let twice = ExploreAsk {
        across: Some(BTreeMap::from([(repo("widgets"), commit('a'))])),
        ..asks(At::Default)
    };
    let refused = explore(&team, &team.bob.actor, twice).await;
    assert_eq!(refusal(refused).0, "invalid_question");
}

/// The first part of an answer over both repositories, with what goes on with it.
async fn first_part(team: &Team, who: &Actor) -> (TeamAnswer<Exploration>, Continuation) {
    let ask = ExploreAsk {
        limit: 1,
        ..everywhere()
    };
    let told = explore(team, who, ask).await.unwrap();
    let more = told.answer.more.clone().unwrap();
    (told, more)
}

fn going_on(more: &Continuation) -> ExploreAsk {
    ExploreAsk {
        limit: 1,
        more: Some(more.clone()),
        ..everywhere()
    }
}

#[tokio::test]
async fn an_answer_goes_on_over_the_snapshots_it_began_with_until_they_are_let_go() {
    let team = Team::with(OPEN).await;
    let bob = &team.bob.actor;
    let widgets = team.put("widgets", "main", 'a', TOTALS);
    let gadgets = team.put("gadgets", "main", 'a', TOTALS);
    let whole = explore(&team, bob, asks(At::Default)).await.unwrap();
    assert!(whole.answer.more.is_none());
    assert_eq!(team.archive.lent_until(widgets), None);

    let (_, more) = first_part(&team, bob).await;
    for snapshot in [widgets, gadgets] {
        assert_eq!(team.archive.lent_until(snapshot), Some(15 * 60));
    }
    team.put("widgets", "main", 'b', &[]);
    team.put("gadgets", "main", 'b', &[]);
    team.advance(Duration::minutes(10));
    let second = explore(&team, bob, going_on(&more)).await.unwrap();
    assert_eq!(second.answer.actual.snapshot, widgets);
    assert_eq!(second.answer.also[0].snapshot, gadgets);
    for snapshot in [widgets, gadgets] {
        assert_eq!(team.archive.lent_until(snapshot), Some(25 * 60));
    }

    team.archive.drop_snapshot(gadgets);
    let expired = explore(&team, bob, going_on(&more)).await;
    assert_eq!(refusal(expired).0, "view_expired");
}

#[tokio::test]
async fn an_answer_does_not_go_on_under_other_rights_or_for_another_question() {
    let team = Team::with(OPEN).await;
    let bob = &team.bob.actor;
    team.put("widgets", "main", 'a', TOTALS);
    team.put("widgets", "feature", 'b', TOTALS);
    team.put("gadgets", "main", 'a', TOTALS);
    let (_, more) = first_part(&team, bob).await;
    for other in [
        ExploreAsk {
            question: "`checkout`".to_owned(),
            ..going_on(&more)
        },
        ExploreAsk {
            at: At::Branch(named("feature")),
            ..going_on(&more)
        },
        ExploreAsk {
            across: None,
            ..going_on(&more)
        },
        going_on(&Continuation::from("made up".to_owned())),
    ] {
        let refused = refusal(explore(&team, bob, other).await);
        assert_eq!(refused.0, "invalid_continuation");
    }

    team.store_settings(CLOSED).await;
    let narrower = refusal(explore(&team, bob, going_on(&more)).await);
    assert_eq!(narrower.0, "scope_changed");
    let (_, more) = first_part(&team, bob).await;
    team.store_settings(OPEN).await;
    let wider = refusal(explore(&team, bob, going_on(&more)).await);
    assert_eq!(wider.0, "scope_changed");
}

#[tokio::test]
async fn texts_are_shown_only_while_the_settings_of_their_repository_admit_them() {
    let team = Team::with(OPEN).await;
    team.put("widgets", "main", 'a', TOTALS);
    let fragment = async || {
        let told = explore(&team, &team.bob.actor, asks(At::Default)).await;
        let mut fragments = told.unwrap().answer.result.fragments;
        assert_eq!(fragments.len(), 1);
        let fragment = fragments.remove(0);
        assert_eq!(fragment.address.path, path("src/total.rs"));
        assert_eq!(fragment.local, None);
        (fragment.text, fragment.origin)
    };
    assert_eq!(fragment().await, (None, TextOrigin::None));
    team.store_settings(&OPEN.replace("widgets\"}", "widgets\",\"code\":{\"texts\":true}}"))
        .await;
    let shown = Some("fn total { 1 }".to_owned());
    assert_eq!(fragment().await, (shown, TextOrigin::Archive));
    team.store_settings(OPEN).await;
    assert_eq!(fragment().await, (None, TextOrigin::None));
}

#[tokio::test]
async fn a_question_that_takes_too_long_is_stopped() {
    let team = Team::with(OPEN).await;
    team.put("widgets", "main", 'a', TOTALS);
    team.fakes.clock.run_by(Duration::seconds(3));
    let told = explore(&team, &team.bob.actor, asks(At::Default)).await;
    let stopped = match told {
        Ok(told) => told.answer.stopped(),
        Err(CodeError::Engine(EngineError::Stopped(reason))) => Some(reason),
        Err(other) => panic!("{other}"),
    };
    assert_eq!(stopped, Some(StopReason::Time));
}

#[tokio::test]
async fn the_type_at_a_place_is_asked_by_line_and_column() {
    let team = Team::with(OPEN).await;
    let main = team.put("widgets", "main", 'a', TOTALS);
    let at = async |line, column| {
        let ask = TypeAsk {
            repository: repo("widgets"),
            at: At::Default,
            path: path("src/total.rs"),
            place: Place { line, column },
        };
        TypeInTeam::new(&team.deps)
            .execute(&team.bob.actor, ask)
            .await
    };
    let told = at(1, 4).await.unwrap();
    assert_eq!(told.answer.actual.snapshot, main);
    assert_eq!(told.branch.unwrap().name, named("main"));
    assert_eq!(at(9, 1).await.unwrap_err().code(), "no_such_place");
}
