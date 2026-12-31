//! A candidate to put before those who may approve it.

use std::collections::BTreeMap;

use yw_domain::commit::CommitSha;
use yw_domain::item::ExternalRef;
use yw_domain::proposal::{
    CandidateDigest, ProposedBase, ProposedCandidate, ProposedChange, ProposedCheck, ProposedName,
    WayDigest, WayToPublish,
};
use yw_domain::recipient::RecipientName;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::session::HostName;

use super::START;

/// A candidate of one change for `production`. Another digit makes another one.
pub(crate) fn candidate(digit: char) -> ProposedCandidate {
    let name = |text| ProposedName::parse(text).unwrap();
    let commit = |digit: char| CommitSha::parse_full(&digit.to_string().repeat(40)).unwrap();
    ProposedCandidate {
        candidate: CandidateDigest::parse(&digit.to_string().repeat(64)).unwrap(),
        name: name("release"),
        recipient: RecipientName::parse("production").unwrap(),
        base: ProposedBase {
            name: name("main"),
            commit: commit('b'),
        },
        commit: commit(digit),
        changes: vec![ProposedChange {
            name: name("12"),
            revision: commit('c'),
            title: ForeignLine::of("Tax rates"),
            item: Some(ExternalRef::parse("gh:acme/widgets#42").unwrap()),
            adds: 2,
        }],
        check: ProposedCheck {
            by: vec![name("tests")],
            at: START,
            host: HostName::parse("alice-mac").unwrap(),
        },
        way: WayToPublish {
            program: name("deploy"),
            version: name("1.0.0"),
            settings: BTreeMap::new(),
            variables: Vec::new(),
            digest: WayDigest::parse(&"d".repeat(64)).unwrap(),
        },
        way_back: None,
        by_hand: Vec::new(),
        leaves_out: None,
    }
}
