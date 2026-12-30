//! From which pull request a run may begin, how a branch of its own may be called, what of a start does
//! not go together, and how it travels.

use serde_json::json;

use super::RunKey;
use super::agents::ProfileName;
use super::start_point::{
    Agreed, Began, BeganFrom, FromPull, NewBranchName, OpensAs, PullFacts, PullHome, PullRefused,
    PullState, PullWay, StartMisfit, StartsFrom, go_together,
};
use crate::commit::CommitSha;
use crate::member::ExternalLogin;
use crate::radar::BranchName;
use crate::review::PrRef;

fn branch(name: &str) -> BranchName {
    BranchName::parse(name).unwrap()
}

fn commit(digit: &str) -> CommitSha {
    CommitSha::parse(&digit.repeat(40)).unwrap()
}

fn login(name: &str) -> ExternalLogin {
    ExternalLogin::parse(name).unwrap()
}

fn from_pull(way: PullWay) -> FromPull {
    FromPull {
        pr: PrRef::parse("acme/widgets#12").unwrap(),
        head: commit("a"),
        way,
        agreed: Agreed::default(),
    }
}

/// An open pull request of alice, who asks, at the commit she saw.
fn alices() -> PullFacts {
    PullFacts {
        state: PullState::Open,
        home: PullHome::Own,
        head: commit("a"),
        branch: Some(branch("alice/12-rates")),
        base: Some(branch("main")),
        is_default: false,
        is_protected: false,
        author: Some(login("alice")),
        signed_in: login("Alice"),
    }
}

/// What makes another pull request of Alice's.
type Change = fn(&mut PullFacts);

#[test]
fn no_run_begins_from_a_pull_request_that_is_over_elsewhere_or_on_a_branch_others_rely_on() {
    let on = || branch("alice/12-rates");
    let wrong: [(Change, PullRefused); 9] = [
        (|pull| pull.state = PullState::Merged, PullRefused::Merged),
        (|pull| pull.state = PullState::Closed, PullRefused::Closed),
        (
            |pull| pull.home = PullHome::Elsewhere,
            PullRefused::Elsewhere,
        ),
        (|pull| pull.branch = None, PullRefused::BranchUnfit),
        (
            |pull| pull.is_default = true,
            PullRefused::BranchIsDefault { branch: on() },
        ),
        (
            |pull| pull.is_protected = true,
            PullRefused::BranchIsProtected { branch: on() },
        ),
        (
            |pull| pull.base.clone_from(&pull.branch),
            PullRefused::BranchIsBase { branch: on() },
        ),
        (
            |pull| pull.head = commit("b"),
            PullRefused::Moved {
                seen: commit("a"),
                is: commit("b"),
            },
        ),
        (
            |pull| {
                pull.state = PullState::Merged;
                pull.head = commit("b");
            },
            PullRefused::Merged,
        ),
    ];
    for way in [PullWay::GoOn, PullWay::Beside] {
        assert_eq!(from_pull(way).may_begin(&alices()), Ok(()));
        for (change, refused) in &wrong {
            let mut pull = alices();
            change(&mut pull);
            let answer = from_pull(way).may_begin(&pull);
            assert_eq!(answer.as_ref(), Err(refused), "{way:?}");
        }
    }
}

#[test]
fn a_branch_of_a_fork_may_be_called_as_one_others_rely_on_here() {
    let mut pull = PullFacts {
        home: PullHome::Fork,
        branch: Some(branch("main")),
        is_default: true,
        is_protected: true,
        ..alices()
    };
    assert_eq!(pull.can_be_begun_from(), Ok(()));
    pull.home = PullHome::Own;
    assert!(pull.can_be_begun_from().is_err());
}

#[test]
fn work_in_the_branch_of_another_and_the_code_of_a_fork_each_need_a_word_of_their_own() {
    let bobs = PullFacts {
        author: Some(login("bob")),
        ..alices()
    };
    let nobodys = PullFacts {
        author: None,
        ..alices()
    };
    let fork = PullFacts {
        home: PullHome::Fork,
        ..alices()
    };
    let (go_on, beside) = (PullWay::GoOn, PullWay::Beside);
    let none = Agreed::default();
    let their_branch = Agreed {
        their_branch: true,
        ..none
    };
    let fork_code = Agreed {
        fork_code: true,
        ..none
    };
    let not_agreed = |author: Option<&str>| {
        Err(PullRefused::TheirBranch {
            author: author.map(login),
        })
    };
    for (pull, way, agreed, answer) in [
        (&bobs, beside, none, Ok(())),
        (&bobs, go_on, none, not_agreed(Some("bob"))),
        (&bobs, go_on, fork_code, not_agreed(Some("bob"))),
        (&bobs, go_on, their_branch, Ok(())),
        (&nobodys, go_on, none, not_agreed(None)),
        (&fork, beside, none, Err(PullRefused::ForkCode)),
        (&fork, beside, their_branch, Err(PullRefused::ForkCode)),
        (&fork, beside, fork_code, Ok(())),
        (&fork, go_on, fork_code, Err(PullRefused::ForkTakesNoPush)),
    ] {
        let from = FromPull {
            agreed,
            ..from_pull(way)
        };
        assert_eq!(from.may_begin(pull), answer, "{way:?} {agreed:?} {pull:?}");
    }
}

#[test]
fn a_run_goes_on_unasked_only_in_the_pull_request_of_its_person_on_a_branch_that_is_here() {
    let bobs = PullFacts {
        author: Some(login("bob")),
        ..alices()
    };
    let own_from_a_fork = PullFacts {
        home: PullHome::Fork,
        ..alices()
    };
    for (pull, way) in [
        (alices(), PullWay::GoOn),
        (bobs, PullWay::Beside),
        (own_from_a_fork, PullWay::Beside),
    ] {
        assert_eq!(pull.usual_way(), way, "{pull:?}");
    }
}

#[test]
fn a_new_branch_is_called_so_that_git_takes_the_name_for_nothing_else_and_a_person_sees_all_of_it()
{
    let good = "alice/42-round+half";
    assert_eq!(NewBranchName::parse(good).unwrap().as_str(), good);
    for bad in ["a..b", "+alice/42-round", "HEAD", "alice/42\u{202e}round"] {
        assert!(NewBranchName::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_start_says_nothing_of_a_branch_or_a_base_that_it_has_from_its_pull_request_or_run() {
    let base = branch("main");
    let name = NewBranchName::parse("alice/42-round").unwrap();
    let go_on = StartsFrom::Pull(from_pull(PullWay::GoOn));
    let beside = StartsFrom::Pull(from_pull(PullWay::Beside));
    let run = StartsFrom::Run(RunKey::parse("r-0123456789ab").unwrap());
    let not_made = StartsFrom::Run(RunKey::parse("capabilities").unwrap());
    let draft = Some(OpensAs::Draft);
    for (from, base, name, opens, answer) in [
        (None, Some(&base), Some(&name), draft, Ok(())),
        (Some(&beside), None, Some(&name), draft, Ok(())),
        (Some(&run), None, Some(&name), draft, Ok(())),
        (Some(&go_on), None, None, None, Ok(())),
        (
            Some(&beside),
            Some(&base),
            None,
            None,
            Err(StartMisfit::Base),
        ),
        (Some(&run), Some(&base), None, None, Err(StartMisfit::Base)),
        (
            Some(&go_on),
            None,
            Some(&name),
            None,
            Err(StartMisfit::Branch),
        ),
        (Some(&go_on), None, None, draft, Err(StartMisfit::Opens)),
        (Some(&not_made), None, None, None, Err(StartMisfit::Run)),
    ] {
        let together = go_together(base, from, name, opens);
        assert_eq!(together, answer, "{from:?} {base:?} {name:?} {opens:?}");
    }
}

#[test]
fn where_a_run_begins_is_written_in_one_way_and_a_missing_word_agrees_to_nothing() {
    let head = "a".repeat(40);
    let agreed = FromPull {
        agreed: Agreed {
            their_branch: true,
            fork_code: false,
        },
        ..from_pull(PullWay::GoOn)
    };
    let run = RunKey::parse("r-0123456789ab").unwrap();
    for (from, written) in [
        (
            StartsFrom::Pull(agreed),
            json!({"pull": {
                "pr": "acme/widgets#12", "head": head, "way": "go_on",
                "agreed": {"their_branch": true, "fork_code": false},
            }}),
        ),
        (StartsFrom::Run(run.clone()), json!({"run": run})),
    ] {
        assert_eq!(serde_json::to_value(&from).unwrap(), written);
        assert_eq!(serde_json::from_value::<StartsFrom>(written).unwrap(), from);
    }
    let unsaid = json!({"pull": {"pr": "acme/widgets#12", "head": head, "way": "beside"}});
    assert_eq!(
        serde_json::from_value::<StartsFrom>(unsaid).unwrap(),
        StartsFrom::Pull(from_pull(PullWay::Beside))
    );
}

/// A person agreed to one commit, and what is short can come to name another one.
#[test]
fn a_pull_request_to_begin_from_names_its_commit_in_full() {
    let short = json!({"pull": {"pr": "acme/widgets#12", "head": "a".repeat(12), "way": "beside"}});
    assert!(serde_json::from_value::<StartsFrom>(short).is_err());
}

/// What was agreed to is asked anew each time, so a run that is started like this one does not have it.
#[test]
fn a_run_tells_what_it_was_started_with_and_not_what_was_agreed_to() {
    let from = StartsFrom::Pull(FromPull {
        agreed: Agreed {
            their_branch: true,
            fork_code: true,
        },
        ..from_pull(PullWay::Beside)
    });
    let began = Began {
        base: None,
        profile: Some(ProfileName::parse("fast").unwrap()),
        from: Some(BeganFrom::from(&from)),
    };
    let written = json!({
        "profile": "fast", "from": {"pull": {"pr": "acme/widgets#12", "way": "beside"}},
    });
    assert_eq!(serde_json::to_value(&began).unwrap(), written);
    assert_eq!(serde_json::from_value::<Began>(written).unwrap(), began);
}
