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
        assert_eq!(
            failure.is_undone,
            code == "candidate_not_compared",
            "{code}"
        );
    }
}

#[test]
fn what_the_program_said_and_the_server_does_not_have_is_told_on_this_machine_alone() {
    let quoted = || "deploy --token".to_owned();
    let failed = End::Failed(Fault::Said { reason: quoted() });
    let id = "aaaaaaaaaaaa";
    for (publication, told) in [
        (
            Publication::Unrecorded {
                end: failed,
                error: silent(),
            },
            format!(
                "The program told how the publication of candidate {id} ended, and the server did not record \
                 that. The same command looks first, and nothing is done twice."
            ),
        ),
        (
            Publication::NotCompared { why: quoted() },
            format!(
                "Whether candidate {id} is still what the project would let out is not known, so it is not \
                 published."
            ),
        ),
        (
            Publication::NotKnown(Doubt::NoAnswer { why: quoted() }),
            format!(
                "Whether candidate {id} reached production is not known: the program that publishes gave no \
                 answer that can be used. The same command looks again first."
            ),
        ),
        (
            Publication::NotKnown(Doubt::Begun { reason: quoted() }),
            format!(
                "Whether candidate {id} reached production is not known: it was begun and not finished. The \
                 same command looks again first."
            ),
        ),
        (
            Publication::NotLive {
                reference: quoted(),
                is_recorded: false,
            },
            format!(
                "The request to publish candidate {id} was accepted, and its version does not work yet. The \
                 server could not be told of that. The same command goes on waiting."
            ),
        ),
    ] {
        let failure = ended(publication, &proposal()).unwrap_err();
        assert!(failure.message.contains("eploy --token"), "{failure:?}");
        assert_eq!(failure.told.as_deref(), Some(told.as_str()));
    }
}

#[test]
fn a_reason_is_told_elsewhere_as_far_as_it_may_be_told_itself() {
    let uncompared = |why: &Failure| {
        let why = why.message.clone();
        ended(Publication::NotCompared { why }, &proposal()).unwrap_err()
    };
    let head = "Whether candidate aaaaaaaaaaaa is still what the project would let out is not known, so it is \
                not published.";
    let open = Failure::config("busy", "Another candidate is being checked.");
    let failure = for_a_reason(uncompared(&open), &open);
    let whole = format!("{head} Another candidate is being checked.");
    assert_eq!((failure.message, failure.told), (whole, None));

    let quoting = Failure::config("not_listed", "It printed --token.").telling("It failed.");
    let failure = for_a_reason(uncompared(&quoting), &quoting);
    assert_eq!(failure.told, Some(format!("{head} It failed.")));
}
