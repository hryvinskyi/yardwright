use super::*;
use crate::use_cases::documents::statements::testing::{
    commit, digest, found, proof, repo, written,
};

use CheckLevel::{Behaviour, Definition, Exists, Signature, Text};

fn asked(address: &str) -> AddressAsked {
    AddressAsked {
        written: written(address),
        reaches: None,
        repo: Some(repo("api")),
        level: None,
    }
}

fn offered(address: &str) -> OfferedAddress {
    OfferedAddress {
        asked: asked(address),
        seen: None,
    }
}

/// An address that a machine saw with this proof.
fn seen(address: &str, proof: CodeProof) -> OfferedAddress {
    OfferedAddress {
        asked: asked(address),
        seen: Some(SeenAddress {
            path: "src/seen.rs".to_owned(),
            symbol: None,
            proof,
        }),
    }
}

fn of(offer: Vec<OfferedAddress>, left_out: &[&str]) -> Result<Claimed, StatementRefused> {
    let in_text = ["fees", "rates", "tax"].map(written).into();
    let left_out = left_out.iter().map(|text| written(text)).collect();
    let commits = [(repo("api"), commit("aaaa"))].into();
    Claimed::of(&in_text, offer, &left_out, &commits)
}

#[test]
fn a_statement_rests_on_all_that_its_text_names_but_what_is_left_out() {
    let mut call = offered("fees");
    call.asked.reaches = Some(written("rates"));
    for (offer, left_out, expected) in [
        (vec![], &[][..], &["fees", "rates", "tax"][..]),
        (vec![], &["rates"], &["fees", "tax"]),
        (
            vec![offered("fees_test")],
            &[],
            &["fees_test", "fees", "rates", "tax"],
        ),
        (vec![offered("tax")], &[], &["tax", "fees", "rates"]),
        // The proof of a call is of both ends.
        (vec![call], &[], &["fees", "tax"]),
    ] {
        let claimed = of(offer, left_out).unwrap().asked().into_iter();
        let claimed: Vec<String> = claimed.map(|one| one.written.to_string()).collect();
        assert_eq!(claimed, expected, "{left_out:?}");
    }
}

#[test]
fn an_address_is_looked_at_on_the_level_that_is_named_or_was_seen() {
    let named = |level| {
        let mut one = offered("fees");
        one.asked.level = level;
        one
    };
    let call = |level| {
        let mut one = named(level);
        one.asked.reaches = Some(written("rates"));
        one
    };
    let on = |one: OfferedAddress, level| {
        let mut one = one;
        one.asked.level = level;
        one
    };
    let text = || seen("fees", proof(Text, 1));
    for (offer, expected) in [
        (named(None), Ok(None)),
        (named(Some(Signature)), Ok(Some(Signature))),
        (text(), Ok(Some(Text))),
        (on(text(), Some(Text)), Ok(Some(Text))),
        (on(text(), Some(Signature)), Err(AddressFault::OtherLevel)),
        (call(None), Ok(Some(Behaviour))),
        (call(Some(Definition)), Err(AddressFault::LevelOfCall)),
        (named(Some(Behaviour)), Err(AddressFault::LevelOfCall)),
    ] {
        let what = format!("{offer:?}");
        let level = of(vec![offer], &[]).map(|claimed| claimed.asked()[0].level);
        let expected = expected.map_err(|fault| invalid(&written("fees"), fault));
        assert_eq!(level, expected, "{what}");
    }
}

#[test]
fn what_nothing_can_answer_is_refused() {
    let mut elsewhere = seen("fees", proof(Text, 1));
    elsewhere.asked.repo = Some(repo("web"));
    let mut nowhere = elsewhere.clone();
    nowhere.asked.repo = None;
    let twice = vec![offered("fees"), offered("fees")];
    for (offer, left_out, address, fault) in [
        (vec![], &["fee"][..], "fee", AddressFault::NotInParagraph),
        (
            vec![offered("tax")],
            &["tax"],
            "tax",
            AddressFault::LeftOutToo,
        ),
        (twice, &[], "fees", AddressFault::Twice),
        (vec![elsewhere], &[], "fees", AddressFault::NoCommit),
        (vec![nowhere], &[], "fees", AddressFault::NoCommit),
    ] {
        let refused = of(offer, left_out).unwrap_err();
        assert_eq!(refused, invalid(&written(address), fault));
    }
    let many = |count: usize| {
        let offer = (3..count).map(|number| offered(&format!("fee{number}")));
        of(offer.collect(), &[]).map(|claimed| claimed.asked().len())
    };
    assert_eq!(many(MOST_ADDRESSES), Ok(MOST_ADDRESSES));
    let (count, most) = (MOST_ADDRESSES + 1, MOST_ADDRESSES);
    assert_eq!(many(count), Err(StatementRefused::TooMany { count, most }));
}

/// What comes of `offer`, or of an address that is only written in the paragraph, when this is the answer.
fn proven(
    offer: Option<OfferedAddress>,
    answer: AddressAnswer,
    known: &[&str],
) -> Result<Vec<CheckedAddress>, StatementRefused> {
    let in_text = match offer {
        Some(_) => BTreeSet::new(),
        None => [written("fees")].into(),
    };
    let commits = [(repo("api"), commit("aaaa"))].into();
    let offer = offer.into_iter().collect();
    let claimed = Claimed::of(&in_text, offer, &[].into(), &commits).unwrap();
    let known = known.iter();
    let known = known.map(|text| (written(text), GoneReason::NoFile));
    claimed.proven(vec![answer], &[repo("api")].into(), &known.collect())
}

fn unknown(reason: DoubtReason) -> AddressAnswer {
    AddressAnswer::Unknown {
        repos: [repo("api")].into(),
        reason,
    }
}

#[test]
fn the_proof_of_the_graph_counts_and_that_of_a_machine_only_where_the_graph_has_none() {
    use ProofSource::{Machine, Server};
    let there = |code| found("api", Holds::Proof(proof(Definition, code)));
    let by_machine = |code| Some(seen("fees", proof(Definition, code)));
    let of_other_rules = || {
        let mut other = proof(Definition, 2);
        other.rules = yw_domain::statement::ProofRules::parse("rules 2").unwrap();
        Some(seen("fees", other))
    };
    let lines = |file| {
        let mut lines = proof(Text, 3);
        lines.files = Some(digest(file));
        Some(seen("fees", lines))
    };
    let only_file = || found("api", Holds::FileOnly(digest(9)));
    let gone = || AddressAnswer::Gone {
        repo: repo("api"),
        reason: GoneReason::NoFile,
    };
    let no_graph = || unknown(DoubtReason::NoGraph);
    let not_in_graph = || unknown(DoubtReason::NotInGraph);
    for (offer, answer, expected) in [
        (None, there(1), Some((Server, 1))),
        (Some(offered("fees")), there(1), Some((Server, 1))),
        (by_machine(1), there(1), Some((Server, 1))),
        (of_other_rules(), there(1), Some((Server, 1))),
        (by_machine(2), there(1), None),
        (lines(9), only_file(), Some((Machine, 3))),
        (lines(8), only_file(), None),
        (by_machine(2), no_graph(), Some((Machine, 2))),
        (by_machine(2), not_in_graph(), Some((Machine, 2))),
        (by_machine(2), gone(), None),
        (by_machine(2), AddressAnswer::Nothing, None),
    ] {
        let what = format!("{offer:?}, {answer:?}");
        let result = proven(offer, answer, &[]);
        let result = result.map(|all| (all[0].source, all[0].proof.digest.clone()));
        let address = written("fees");
        let expected = expected
            .map(|(source, code)| (source, digest(code)))
            .ok_or(StatementRefused::EvidenceDiffers { address });
        assert_eq!(result, expected, "{what}");
    }
}

#[test]
fn an_address_without_a_proof_is_named_with_what_is_lacking() {
    let gone = || AddressAnswer::Gone {
        repo: repo("api"),
        reason: GoneReason::LetterCase,
    };
    let no_call = AddressAnswer::NoCall { repo: repo("api") };
    let levels = || BTreeSet::from([Exists, Signature]);
    let other_level = found("api", Holds::NoSuchLevel(levels()));
    let only_file = found("api", Holds::FileOnly(digest(9)));
    let no_graph = || unknown(DoubtReason::NoGraph);
    let with = || Some(offered("fees"));
    let known = &["fees"][..];
    for (offer, answer, known, lack) in [
        (None, gone(), &[][..], Lack::Gone(GoneReason::LetterCase)),
        (with(), no_call, &[], Lack::NoCall),
        (with(), other_level, &[], Lack::Levels(levels())),
        (None, only_file, &[], Lack::Levels([Exists].into())),
        (
            None,
            unknown(DoubtReason::Ambiguous),
            &[],
            Lack::Unknown(DoubtReason::Ambiguous),
        ),
        (
            None,
            unknown(DoubtReason::NotInGraph),
            &[],
            Lack::Unknown(DoubtReason::NotInGraph),
        ),
        (with(), no_graph(), &[], Lack::Unknown(DoubtReason::NoGraph)),
        (None, no_graph(), known, Lack::Unknown(DoubtReason::NoGraph)),
        (with(), AddressAnswer::Nothing, &[], Lack::NotFound),
        (
            None,
            AddressAnswer::Nothing,
            known,
            Lack::Gone(GoneReason::NoFile),
        ),
    ] {
        let what = format!("{answer:?}, {known:?}");
        let refused = proven(offer, answer, known).unwrap_err();
        let lacking = vec![(written("fees"), lack)];
        assert_eq!(
            refused,
            StatementRefused::EvidenceIncomplete { lacking },
            "{what}"
        );
    }
    for answer in [no_graph(), AddressAnswer::Nothing] {
        let refused = proven(None, answer, &[]).unwrap_err();
        assert_eq!(refused, StatementRefused::NoCode);
    }
}

#[test]
fn what_leads_to_a_closed_repository_says_nothing_else() {
    let (api, web) = (repo("api"), repo("web"));
    let mut in_web = offered("fees");
    in_web.asked.repo = Some(web.clone());
    for (offer, answer) in [
        (None, found("web", Holds::Proof(proof(Definition, 1)))),
        (
            None,
            AddressAnswer::Gone {
                repo: web.clone(),
                reason: GoneReason::NoFile,
            },
        ),
        (None, AddressAnswer::NoCall { repo: web.clone() }),
        (
            None,
            AddressAnswer::Apart {
                repos: [api.clone(), web.clone()],
            },
        ),
        (
            None,
            AddressAnswer::Unknown {
                repos: [api.clone(), web.clone()].into(),
                reason: DoubtReason::Ambiguous,
            },
        ),
        (Some(in_web), AddressAnswer::Nothing),
    ] {
        let what = format!("{answer:?}");
        let refused = proven(offer, answer, &[]).unwrap_err();
        let address = written("fees");
        assert_eq!(
            refused,
            StatementRefused::RepositoryClosed { address },
            "{what}"
        );
    }
    let repos = [api.clone(), api];
    let apart = proven(None, AddressAnswer::Apart { repos }, &[]).unwrap_err();
    assert_eq!(apart, invalid(&written("fees"), AddressFault::Apart));
}
