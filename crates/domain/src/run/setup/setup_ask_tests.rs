//! Which answers of a machine are answers to what it was asked.

use serde_json::json;

use super::{SealedText, SetupAnswer, SetupClosed, SetupDigest, SetupRefusal, SetupWant};
use crate::item::SendingKey;
use crate::proposal::ProposalWords;
use crate::run::RunReason;
use crate::run::candidates::{CandidateAnswer, CandidateRefusal, CandidateWant};
use crate::run::setup_tests::draft;
use crate::run::starts::{OfferedPulls, Starts};
use crate::run::tree_files::TreeFiles;

/// A machine whose runs work in some way.
fn standing() -> SetupAnswer {
    let agent = json!({"program": "any"});
    let standing = json!({"stands": {
        "setup": {
            "implementer": agent, "reviewer": agent, "profiles": {}, "pipeline": null,
            "base": "in_file", "branch_prefix": null,
            "pull_request": {
                "describe": false, "draft": false, "template": "none", "own_template": "absent",
            },
        },
        "digest": "a".repeat(64), "programs": [], "pipelines": {}, "described": [], "made": [],
    }});
    serde_json::from_value(standing).unwrap()
}

#[test]
fn a_machine_answers_what_it_was_asked() {
    let sealed = || SealedText::parse("Zm9v").unwrap();
    let change = SetupWant::Change {
        key: SendingKey::parse("c-1").unwrap(),
        seen: SetupDigest::parse(&"a".repeat(64)).unwrap(),
        wanted: Box::new(draft().parse().unwrap()),
    };
    let files = TreeFiles::new(Vec::new(), true).unwrap();
    let starts = SetupAnswer::Starts(Box::new(Starts {
        pulls: OfferedPulls::Unread {
            why: RunReason::parse("the forge does not answer").unwrap(),
        },
        branches: Vec::new(),
        all_branches: true,
        runs: Vec::new(),
        all_runs: true,
    }));
    let candidates = |why| SetupAnswer::Candidates(Box::new(CandidateAnswer::Refused(why)));
    let why = ProposalWords::parse("It is not valid.").unwrap();
    let asked = [
        SetupWant::Read,
        change,
        SetupWant::Sealed { sealed: sealed() },
        SetupWant::Files { sought: None },
        SetupWant::Starts { search: None },
        SetupWant::Candidates {
            candidates: CandidateWant::Look { candidate: None },
        },
        SetupWant::End,
    ];
    for (answer, answers) in [
        (standing(), [true, true, false, false, false, false, false]),
        (
            SetupAnswer::Closed(SetupClosed::NoFile),
            [true, true, false, false, false, false, false],
        ),
        (
            SetupAnswer::Closed(SetupClosed::Unusable),
            [true, true, false, false, false, false, false],
        ),
        (
            SetupAnswer::Closed(SetupClosed::Commands),
            [false, false, true, false, false, false, false],
        ),
        (
            SetupAnswer::Refused(SetupRefusal::Linked),
            [false, true, false, false, false, false, false],
        ),
        (
            SetupAnswer::Sealed(sealed()),
            [false, false, true, false, false, false, false],
        ),
        (
            SetupAnswer::NotOpened,
            [false, false, true, false, false, false, false],
        ),
        (
            SetupAnswer::Files(files),
            [false, false, false, true, false, false, false],
        ),
        (starts, [false, false, false, false, true, false, false]),
        (
            candidates(CandidateRefusal::Unreadable(why)),
            [false, false, false, false, false, true, false],
        ),
        (
            candidates(CandidateRefusal::NotFromBrowser),
            [false, false, false, false, false, false, false],
        ),
        (
            SetupAnswer::Ends,
            [false, false, false, false, false, false, true],
        ),
    ] {
        let taken = asked.each_ref().map(|want| want.is_answered_by(&answer));
        assert_eq!(
            taken, answers,
            "{answer:?} to a read, a change, a sealed, files, starts, a look at candidates, an end"
        );
    }
}
