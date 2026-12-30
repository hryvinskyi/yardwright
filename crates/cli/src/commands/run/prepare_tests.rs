//! What is told of a branch that a run cannot have.

use yw_domain::commit::CommitSha;
use yw_run_local::BranchPlace;

use super::*;

/// The whole sentence is for the person at the machine; what leaves it names no tree and no branch but
/// that of the person's own pull request.
#[test]
fn a_branch_that_a_run_cannot_have_is_refused_by_what_is_in_the_way_and_only_told_there_where() {
    let branch = |name| BranchName::parse(name).unwrap();
    let commit = |digit: &str| CommitSha::parse(&digit.repeat(40)).unwrap();
    for (error, code, said_here, told) in [
        (
            TreeError::OpenElsewhere {
                branch: branch("alice/rates"),
                tree: "/home/alice/rates".into(),
            },
            "run_branch_open_elsewhere",
            "is open in /home/alice/rates",
            "is open in another worktree on this machine",
        ),
        (
            TreeError::HasOwnCommits {
                branch: branch("alice/rates"),
                commits: 2,
            },
            "run_branch_has_own_commits",
            "alice/rates has commits on this machine",
            "alice/rates has commits on this machine",
        ),
        (
            TreeError::Moved {
                seen: commit("b"),
                is: Some(commit("c")),
            },
            "run_pull_moved",
            "look at it again",
            "look at it again",
        ),
        (
            TreeError::NameTaken {
                wanted: branch("alice/rates"),
                by: branch("bob/private"),
                at: BranchPlace::Remote("upstream".to_owned()),
            },
            "run_branch_taken",
            "bob/private",
            "branch at the remote keeps",
        ),
    ] {
        let refused = not_had(&error).unwrap();
        assert_eq!(refused.code, code);
        assert!(refused.message.contains(said_here), "{}", refused.message);
        let elsewhere = refused.told.unwrap();
        assert!(elsewhere.contains(told), "{elsewhere}");
        for kept_here in ["/home/alice", "bob/private", "upstream"] {
            assert!(!elsewhere.contains(kept_here), "{elsewhere}");
        }
    }
}
