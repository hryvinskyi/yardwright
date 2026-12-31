use serde_json::json;

use yw_candidate::Revision;

use super::*;
use crate::failure::Kind;

fn proposal() -> CandidateProposal {
    let proposal = json!({
        "id": 12,
        "candidate": "a".repeat(64),
        "name": "release",
        "recipient": "production",
        "commit": "a".repeat(40),
        "changes": 1,
        "by": "bob",
        "at": "2026-03-02T09:00:00Z",
        "state": "approved",
        "approved": {"by": "alice", "at": "2026-03-02T10:00:00Z"},
        "led": null,
        "closed": null,
        "end": null,
    });
    serde_json::from_value(proposal).unwrap()
}

fn live() -> End {
    End::Live {
        version: "1.4.2".to_owned(),
        names_commit: true,
    }
}

fn refused() -> End {
    let reason = "the branch is locked".to_owned();
    End::Refused { reason }
}

fn silent() -> Failure {
    Failure::unreachable("network", "The server cannot be reached.")
}

/// Whoever runs the command by a script goes by the exit status: 1 is an end, and 3 is one that is not known.
#[test]
fn only_what_is_recorded_is_an_end_and_everything_else_says_what_is_known() {
    assert!(ended(Publication::Ended(live()), &proposal()).is_ok());
    let said = Fault::Said {
        reason: "out of memory".to_owned(),
    };
    let other = Fault::OtherCommit {
        version: "1.4.1".to_owned(),
        commit: Revision::parse("b".repeat(40)).unwrap(),
    };
    let why = || "the list did not come".to_owned();
    let not_live = |is_recorded| Publication::NotLive {
        reference: "deploys/41".to_owned(),
        is_recorded,
    };
    let unrecorded = |end| Publication::Unrecorded {
        end,
        error: silent(),
    };
    let doubt = Publication::NotKnown;
    let denied = Failure::refused("not_approved", "Nobody approved it.");
    for (publication, kind, code, words) in [
        (
            Publication::Ended(End::Failed(said)),
            Kind::Refused,
            "publication_failed",
            "failed: Out of memory. Its proposal is closed",
        ),
        (
            Publication::Ended(End::Failed(other)),
            Kind::Refused,
            "publication_failed",
            "1.4.1 works at production, and that is another commit, bbbbbbbbbbbb.",
        ),
        (
            Publication::Ended(refused()),
            Kind::Refused,
            "publication_refused",
            "nothing was done: The branch is locked. It stays approved.",
        ),
        (
            unrecorded(live()),
            Kind::Unreachable,
            "outcome_not_recorded",
            "works at production as 1.4.2. The server did not record that: The server cannot be reached.",
        ),
        (
            Publication::Outdated {
                what: vec!["#7 is not listed any more".to_owned(), why()],
            },
            Kind::Refused,
            "candidate_outdated",
            ":\n  #7 is not listed any more\n  the list did not come\n",
        ),
        (
            Publication::NotCompared { why: why() },
            Kind::Unreachable,
            "candidate_not_compared",
            "so it is not published. The list did not come.",
        ),
        (
            doubt(Doubt::NoAnswer { why: why() }),
            Kind::Unreachable,
            "publication_not_known",
            "is not known. The list did not come. The same command",
        ),
        (
            doubt(Doubt::Absent),
            Kind::Unreachable,
            "publication_not_known",
            "sees nothing of it",
        ),
        (
            doubt(Doubt::Begun { reason: why() }),
            Kind::Unreachable,
            "publication_not_known",
            "begun and not finished: The list did not come.",
        ),
        (
            not_live(true),
            Kind::Unreachable,
            "not_live_yet",
            "accepted as deploys/41, and its version does not work yet. The same",
        ),
        (
            not_live(false),
            Kind::Unreachable,
            "not_live_yet",
            "work yet. The server could not be told of that. The same",
        ),
        (
            Publication::Stopped,
            Kind::Unreachable,
            "stopped",
            "goes on with the publication",
        ),
        (
            Publication::Denied(denied),
            Kind::Refused,
            "not_approved",
            "Nobody approved it.",
        ),
        (
            Publication::NoAnswer(silent()),
            Kind::Unreachable,
            "network",
            "cannot be reached",
        ),
    ] {
        let failure = ended(publication, &proposal()).unwrap_err();
        assert_eq!((failure.kind, failure.code.as_str()), (kind, code));
        assert!(failure.message.contains(words), "{}", failure.message);
    }
}
