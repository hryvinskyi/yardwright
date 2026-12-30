//! What a start in a pull request makes of what the forge, the project and the server say.

use serde_json::json;
use yw_client::api::Status;
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::run::start_point::{FromPull, PullWay};
use yw_run::{NamedPullError, NamedPullRequest};

use super::super::super::passing::{ItsClaim, whose};
use super::*;

const PULL: &str = "acme/widgets#12";

fn commit(digit: &str) -> CommitSha {
    CommitSha::parse(&digit.repeat(40)).unwrap()
}

/// Alice's pull request, open and at the commit `bbb…`, as she reads it signed in as `who`.
pub(in super::super) fn named(who: &str, is_of_default: bool) -> NamedPullRequest {
    let branch = |name| yw_run::ForgeBranch::Named(BranchName::parse(name).unwrap());
    NamedPullRequest {
        pull_request: yw_run::PullRequest {
            reference: PULL.parse().unwrap(),
            title: yw_domain::run::foreign_line::ForeignLine::of("Round the rates"),
            author: Some("alice".parse().unwrap()),
            head: branch("alice/rates"),
            head_repository: yw_run::HeadRepository::Own,
            commit: commit("b"),
            base: branch("release/2"),
            draft: false,
        },
        text: "Half a cent is lost.".to_owned(),
        is_of_default,
        state: yw_run::PrState::Open,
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

#[test]
fn a_start_named_in_a_terminal_goes_on_from_the_commit_that_the_pull_request_shows_then() {
    let there = judged(named("alice", false), None, free).unwrap();
    assert_eq!(there.base.as_str(), "release/2");
    let then = there.then;
    assert_eq!(then.asked, seen("b"));
    assert_eq!(then.branch.as_str(), "alice/rates");
    assert_eq!(then.title, "Round the rates");
    assert_eq!(then.text, "Half a cent is lost.");
}

/// Which pull requests a run may begin from is decided elsewhere; here is what that is told, and what
/// becomes of the answer.
#[test]
fn a_pull_request_that_a_run_may_not_go_on_in_is_refused_by_its_name_and_the_reason() {
    let is_alices = |branch: &BranchName| branch.as_str() == "alice/rates";
    for (named, asked, protected, code, says) in [
        (named("alice", true), None, false, REFUSED, "default branch"),
        (named("alice", false), None, true, REFUSED, "is protected"),
        (
            named("alice", false),
            Some(seen("c")),
            false,
            MOVED,
            "look at it again",
        ),
        (
            named("alice", false),
            Some(FromPull {
                pr: "acme/api#12".parse().unwrap(),
                ..seen("b")
            }),
            false,
            REFUSED,
            "of another repository",
        ),
        (
            named("bob", false),
            None,
            false,
            OF_ANOTHER,
            "goes on in your own pull requests alone",
        ),
    ] {
        let refused = judged(named, asked.as_ref(), |branch| {
            protected && is_alices(branch)
        });
        let refused = refused.err().unwrap();
        assert_eq!(refused.code, code);
        assert!(refused.message.contains(PULL), "{}", refused.message);
        assert!(refused.message.contains(says), "{}", refused.message);
    }
}

#[test]
fn a_name_that_leads_to_no_pull_request_is_refused_before_anything_is_read_of_it() {
    let nothing = unread(NamedPullError::Unnamed);
    assert_eq!(
        (nothing.code.as_str(), nothing.told),
        ("pull_unnamed", None)
    );
    let program = unread(NamedPullError::Forge(yw_run::ForgeError::Refused {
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
fn held(item: u64, holder: &str, more: serde_json::Value) -> serde_json::Value {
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

fn status(live: &[serde_json::Value]) -> Status {
    serde_json::from_value(json!({"live": live, "stale": [], "holds": []})).unwrap()
}

/// With the claims `live`, who has item 1 for a run in the pull request: `free`, `own`, or the refusal.
fn told(live: &[serde_json::Value]) -> String {
    let then = judged(named("alice", false), None, free).unwrap().then;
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

#[test]
fn a_run_goes_on_in_a_pull_request_only_where_no_other_claim_is_in_its_way() {
    let review = |pull: &str| {
        let since = "2026-03-02T10:00:00Z";
        json!({"state": "in_review", "review": {"prs": [pull], "since": since, "more": false}})
    };
    let mut at_work = review(PULL);
    at_work["run"] = json!("r-0123456789ab");
    let on_branch = json!({"branches": {"api": "alice/rates"}});
    let elsewhere = json!({"branches": {"web": "alice/rates"}});
    for (what, live, says) in [
        ("nobody has it", vec![], "free"),
        (
            "in review with it",
            vec![held(1, "alice", review(PULL))],
            "own",
        ),
        (
            "in review with another",
            vec![held(1, "alice", review("acme/widgets#13"))],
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
            vec![held(2, "bob", review(PULL))],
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
        let told = told(&live);
        assert!(told.starts_with(says), "{what}: {told}");
        if says.starts_with("run_pull_held") {
            assert!(told.contains("#2"), "{what}: {told}");
        }
    }
}
