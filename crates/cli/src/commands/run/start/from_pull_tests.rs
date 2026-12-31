//! What a start in a pull request makes of what the forge, the project and the server say.

use serde_json::{Value, json};
use yw_client::api::Status;
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::run::start_point::{Agreed, FromPull, PullWay};
use yw_run::{
    ForgeBranch, ForgeError, HeadRepository, NamedPullError, NamedPullRequest, PrState,
    PullRequest, RunKey,
};

use super::super::super::passing::{ItsClaim, whose};
use super::super::fork_code::tests::that_left;
use super::*;

const PULL: &str = "acme/widgets#12";

fn commit(digit: &str) -> CommitSha {
    CommitSha::parse(&digit.repeat(40)).unwrap()
}

/// Alice's pull request, open and at the commit `bbb…`, as she reads it signed in as `who`.
pub(in super::super) fn named(who: &str, is_of_default: bool) -> NamedPullRequest {
    let branch = |name| ForgeBranch::Named(BranchName::parse(name).unwrap());
    NamedPullRequest {
        pull_request: PullRequest {
            reference: PULL.parse().unwrap(),
            title: ForeignLine::of("Round the rates"),
            author: Some("alice".parse().unwrap()),
            head: branch("alice/rates"),
            head_repository: HeadRepository::Own,
            commit: commit("b"),
            base: branch("release/2"),
            draft: false,
            is_of_default,
        },
        text: "Half a cent is lost.".to_owned(),
        state: PrState::Open,
        signed_in: who.parse().unwrap(),
    }
}

fn seen(digit: &str) -> FromPull {
    FromPull {
        pr: PULL.parse().unwrap(),
        head: commit(digit),
        way: PullWay::GoOn,
        agreed: Default::default(),
    }
}

fn free(_: &BranchName) -> bool {
    false
}

/// What a person says of the pull request in a terminal.
fn here(beside: bool, agreed: Agreed) -> PullChoice {
    PullChoice {
        name: "12".to_owned(),
        beside,
        agreed,
    }
}

const NOTHING: Agreed = Agreed {
    their_branch: false,
    fork_code: false,
};
const THEIR_BRANCH: Agreed = Agreed {
    their_branch: true,
    ..NOTHING
};
const FORK_CODE: Agreed = Agreed {
    fork_code: true,
    ..NOTHING
};

/// The same pull request with its branch in a fork.
fn from_a_fork(who: &str) -> NamedPullRequest {
    let mut named = named(who, false);
    named.pull_request.head_repository = HeadRepository::Gone;
    named
}

#[test]
fn a_start_named_in_a_terminal_goes_on_from_the_commit_that_the_pull_request_shows_then() {
    let choice = here(false, NOTHING);
    let there = judged(
        named("alice", false),
        &Asks::Here(&choice),
        &ForkRuns::default(),
        free,
    )
    .unwrap();
    assert_eq!(there.base.as_str(), "release/2");
    assert_eq!(there.beside, None);
    let then = there.then;
    assert_eq!(then.asked, seen("b"));
    assert_eq!(then.branch.as_str(), "alice/rates");
    assert_eq!(then.title, "Round the rates");
    assert_eq!(then.text, "Half a cent is lost.");
    assert!(!then.from_fork);
}

/// Bob reads the pull request of alice.
#[test]
fn a_start_in_a_terminal_works_beside_what_somebody_else_opened_unless_they_may_push_there() {
    for (named, choice, way, says) in [
        (
            named("bob", false),
            here(false, NOTHING),
            PullWay::Beside,
            Some("alice opened acme/widgets#12"),
        ),
        (
            named("bob", false),
            here(false, THEIR_BRANCH),
            PullWay::GoOn,
            None,
        ),
        (
            named("bob", false),
            here(true, NOTHING),
            PullWay::Beside,
            None,
        ),
        (
            named("alice", false),
            here(true, NOTHING),
            PullWay::Beside,
            None,
        ),
        (
            from_a_fork("alice"),
            here(false, FORK_CODE),
            PullWay::Beside,
            Some("acme/widgets#12 is from a fork"),
        ),
    ] {
        let is_fork = named.pull_request.is_from_a_fork();
        let there = judged(named, &Asks::Here(&choice), &ForkRuns::default(), free).unwrap();
        assert_eq!(there.then.asked.way, way, "{says:?}");
        assert_eq!(there.then.asked.agreed, choice.agreed, "{says:?}");
        assert_eq!(there.then.from_fork, is_fork, "{says:?}");
        let told = there.beside.unwrap_or_default();
        assert!(told.starts_with(says.unwrap_or_default()), "{told}");
        assert_eq!(told.is_empty(), says.is_none(), "{told}");
    }
}

/// Which pull requests a run may begin from is decided elsewhere; here is what that is told, and what
/// becomes of the answer.
#[test]
fn a_pull_request_that_a_run_may_not_begin_from_is_refused_by_its_name_and_the_reason() {
    let is_alices = |branch: &BranchName| branch.as_str() == "alice/rates";
    let beside = FromPull {
        way: PullWay::Beside,
        ..seen("b")
    };
    let elsewhere = FromPull {
        pr: "acme/api#12".parse().unwrap(),
        ..seen("b")
    };
    for (named, asked, protected, code, says) in [
        (
            named("alice", true),
            seen("b"),
            false,
            REFUSED,
            "default branch",
        ),
        (
            named("alice", false),
            seen("b"),
            true,
            REFUSED,
            "is protected",
        ),
        (
            named("alice", false),
            seen("c"),
            false,
            MOVED,
            "look at it again",
        ),
        (
            named("alice", false),
            elsewhere,
            false,
            REFUSED,
            "of another repository",
        ),
        (
            named("bob", false),
            seen("b"),
            false,
            OF_ANOTHER,
            "alice opened it, and you did not agree",
        ),
        (
            from_a_fork("alice"),
            beside,
            false,
            REFUSED,
            "you did not agree that its code runs",
        ),
    ] {
        let asks = Asks::Elsewhere(&asked);
        let refused = judged(named, &asks, &ForkRuns::default(), |branch| {
            protected && is_alices(branch)
        });
        let refused = refused.err().unwrap();
        assert_eq!(refused.code, code);
        assert!(refused.message.contains(PULL), "{}", refused.message);
        assert!(refused.message.contains(says), "{}", refused.message);
    }
}

/// Its branch is in the repository, so the forge tells nothing of the fork.
#[test]
fn a_pull_request_with_the_work_of_a_run_with_fork_code_is_known_by_it_and_not_offered_in_the_browser()
 {
    let run = "r-00000000000a";
    for (fork_runs, is_known, in_its_base) in [
        (that_left("alice/1-work", Some(PULL), run), true, false),
        (
            that_left("alice/1-work", Some("acme/widgets#13"), run),
            false,
            false,
        ),
        // Somebody opened it by hand from the branch of that run, or into it.
        (that_left("alice/rates", None, run), true, false),
        (that_left("release/2", None, run), true, true),
    ] {
        let named = named("alice", false);
        let (pull, state) = (named.pull_request.clone(), named.state);
        let choice = here(false, NOTHING);
        let there = judged(named, &Asks::Here(&choice), &fork_runs, free).unwrap();
        let by = there.then.fork_run.as_ref().map(RunKey::as_str);
        assert_eq!(by, is_known.then_some(run));
        assert_eq!(there.then.in_its_base, in_its_base);
        assert!(!there.then.from_fork);

        let offered = offered(pull, state, &"alice".parse().unwrap(), &fork_runs, free);
        let why = offered.why_not.map(|why| why.to_string());
        assert_eq!(why.is_some(), is_known, "{why:?}");
        for says in [run, "the code of a fork", "in a terminal"] {
            assert!(why.as_ref().is_none_or(|why| why.contains(says)), "{why:?}");
        }
    }
}

#[test]
fn a_name_that_leads_to_no_pull_request_is_refused_before_anything_is_read_of_it() {
    let nothing = unread(NamedPullError::Unnamed);
    assert_eq!(
        (nothing.code.as_str(), nothing.told),
        ("pull_unnamed", None)
    );
    let program = unread(NamedPullError::Forge(ForgeError::Refused {
        program: "gh".to_owned(),
        said: "/home/alice/.config/gh is unreadable".to_owned(),
    }));
    let told = program.told.unwrap();
    assert!(
        program.message.contains("/home/alice"),
        "{}",
        program.message
    );
    assert!(!told.contains("alice"), "{told}");
}

/// A claim of `holder` on the item numbered `item`, as the server's status lists it.
fn held(item: u64, holder: &str, more: Value) -> Value {
    let mut claim = json!({
        "item": item, "holder": holder, "session_id": 1, "host": "laptop", "areas": [],
        "claimed_at": "2026-03-02T09:00:00Z", "renewed_at": "2026-03-02T10:00:00Z",
        "last_seen": "2026-03-02T10:00:00Z", "state": "working",
    });
    for (key, value) in more.as_object().unwrap() {
        claim[key] = value.clone();
    }
    let item = json!({
        "id": item, "ref": null, "title": "Round the bill", "status": "open", "repo": null,
        "unlisted_remote": null, "created_by": "alice", "created_at": "2026-03-02T08:00:00Z",
    });
    json!({"item": item, "claim": claim})
}

fn status(live: &[Value]) -> Status {
    serde_json::from_value(json!({"live": live, "stale": [], "holds": []})).unwrap()
}

/// With the claims `live`, who has item 1 for a run that begins from the pull request so: `free`, `own`,
/// or the refusal.
fn told(way: PullWay, from_fork: bool, live: &[Value]) -> String {
    let choice = here(false, NOTHING);
    let there = judged(
        named("alice", false),
        &Asks::Here(&choice),
        &ForkRuns::default(),
        free,
    )
    .unwrap();
    let mut then = there.then;
    then.asked.way = way;
    then.from_fork = from_fork;
    let me = Handle::parse("alice").unwrap();
    let repo = RepoId::parse("api").unwrap();
    match whose(&status(live), &me, ItemId(1), &then, &repo) {
        Ok(ItsClaim::Nobodys) => "free".to_owned(),
        Ok(ItsClaim::Own(claim)) => {
            assert_ne!(claim.claimed_at, claim.renewed_at);
            "own".to_owned()
        }
        Err(refused) => format!("{} {}", refused.code, refused.message),
    }
}

fn in_review(pull: &str) -> Value {
    let since = "2026-03-02T10:00:00Z";
    json!({"state": "in_review", "review": {"prs": [pull], "since": since, "more": false}})
}

#[test]
fn a_run_begins_from_a_pull_request_only_where_no_other_claim_is_in_its_way() {
    let mut at_work = in_review(PULL);
    at_work["run"] = json!("r-0123456789ab");
    let on_branch = json!({"branches": {"api": "alice/rates"}});
    let elsewhere = json!({"branches": {"web": "alice/rates"}});
    for (what, live, says) in [
        ("nobody has it", vec![], "free"),
        (
            "in review with another",
            vec![held(1, "alice", in_review("acme/widgets#13"))],
            "run_item_held You hold this item yourself",
        ),
        (
            "at work by hand",
            vec![held(1, "alice", json!({}))],
            "run_item_held You hold this item yourself",
        ),
        (
            "a run's",
            vec![held(1, "alice", at_work)],
            "run_item_held Run r-0123456789ab",
        ),
        (
            "bob's",
            vec![held(1, "bob", json!({}))],
            "run_item_held bob holds this item",
        ),
        (
            "bob recorded it for another item",
            vec![held(2, "bob", in_review(PULL))],
            "run_pull_held bob",
        ),
        (
            "bob works on its branch",
            vec![held(2, "bob", on_branch.clone())],
            "run_pull_held bob",
        ),
        (
            "bob has a branch of that name in another repository",
            vec![held(2, "bob", elsewhere)],
            "free",
        ),
        (
            "alice has it on another item",
            vec![held(2, "alice", on_branch)],
            "free",
        ),
    ] {
        for way in [PullWay::GoOn, PullWay::Beside] {
            let told = told(way, false, &live);
            assert!(told.starts_with(says), "{what}, {way:?}: {told}");
            if says.starts_with("run_pull_held") {
                assert!(told.contains("#2"), "{what}, {way:?}: {told}");
            }
        }
    }
}

/// The claim would go on naming the branch of the pull request, on which such a run does not work.
#[test]
fn a_claim_in_review_with_the_pull_request_passes_to_a_run_in_it_and_to_none_beside_it() {
    let own = [held(1, "alice", in_review(PULL))];
    assert_eq!(told(PullWay::GoOn, false, &own), "own");
    let beside = told(PullWay::Beside, false, &own);
    assert!(beside.starts_with("run_item_held"), "{beside}");
    assert!(beside.contains("in the pull request itself"), "{beside}");
    let from_fork = told(PullWay::Beside, true, &own);
    assert!(from_fork.starts_with("run_item_held"), "{from_fork}");
    assert!(!from_fork.contains("in the pull request itself"));
}

#[test]
fn a_branch_of_somebody_here_is_not_that_of_a_fork_which_is_called_the_same() {
    let on_branch = json!({"branches": {"api": "alice/rates"}});
    let beside = |claim| told(PullWay::Beside, true, &[held(2, "bob", claim)]);
    assert_eq!(beside(on_branch), "free");
    assert!(beside(in_review(PULL)).starts_with("run_pull_held bob"));
}

#[test]
fn a_pull_request_is_offered_with_what_it_is_to_the_person_and_why_no_run_can_begin_from_it() {
    let offered = |named: NamedPullRequest, protects: fn(&BranchName) -> bool| {
        offered(
            named.pull_request,
            named.state,
            &named.signed_in,
            &ForkRuns::default(),
            protects,
        )
    };
    let usual = offered(named("alice", false), free);
    let shown = (usual.branch.as_str(), usual.base.as_str(), usual.head);
    assert_eq!(shown, ("alice/rates", "release/2", commit("b")));
    assert_eq!(
        (usual.is_own, usual.is_fork, usual.why_not),
        (true, false, None)
    );
    let from_bobs_side = offered(from_a_fork("bob"), free);
    assert_eq!(
        (from_bobs_side.is_own, from_bobs_side.is_fork),
        (false, true)
    );
    let mut into_a_ref = named("alice", false);
    into_a_ref.pull_request.base = ForgeBranch::Unfit("refs/release".parse().unwrap());
    for (named, protects, why) in [
        (
            named("alice", true),
            free as fn(&BranchName) -> bool,
            "Its branch alice/rates is the default branch of the repository.",
        ),
        (
            named("alice", false),
            |branch| branch.as_str() == "alice/rates",
            "Its branch alice/rates is protected.",
        ),
        (
            into_a_ref,
            free,
            "Git does not take the name of its branches for branches.",
        ),
    ] {
        let why_not = offered(named, protects).why_not.unwrap();
        assert_eq!(why_not.as_str(), why);
    }
}
