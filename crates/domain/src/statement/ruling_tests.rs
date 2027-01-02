use std::collections::BTreeMap;

use super::*;
use crate::commit::CommitSha;
use crate::document::ContentDigest;
use crate::ids::{DocumentId, VersionId};
use crate::repo::RepoId;
use crate::statement::{
    AddressText, ChangeReason, CheckLevel, CheckedAddress, CodeProof, GoneReason, ParagraphDigest,
    ProofRules, ProofSource,
};
use crate::testing::ALICE;

use AddressVerdict::{Broken, Changed, Held, Uncertain};

const OTHER: AddressVerdict = Changed(ChangeReason::OtherCode);
const GONE: AddressVerdict = Broken(GoneReason::NoSymbol);
const OUTSIDE: AddressVerdict = Uncertain(DoubtReason::NotInGraph);
const UNREAD: AddressVerdict = Uncertain(DoubtReason::Unread);

fn day(number: i64) -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::days(number)
}

fn address(written: &str, level: CheckLevel) -> CheckedAddress {
    CheckedAddress {
        written: AddressText::parse(written).unwrap(),
        reaches: None,
        repo: RepoId::parse("api").unwrap(),
        path: "src/fees.rs".to_owned(),
        symbol: None,
        commit: CommitSha::parse("abcd").unwrap(),
        proof: CodeProof {
            level,
            digest: ContentDigest::from_bytes([1; 32]),
            files: None,
            rules: ProofRules::parse("1").unwrap(),
        },
        source: ProofSource::Server,
    }
}

/// A check of the day that is its number, in force since a day where one is given.
fn check(id: u64, in_force: Option<i64>, addresses: Vec<CheckedAddress>) -> KeptCheck {
    KeptCheck {
        check: StatementCheck {
            id: CheckId(id),
            document: DocumentId(1),
            paragraph: ParagraphDigest::parse(&"a".repeat(64)).unwrap(),
            version: VersionId(1),
            by: ALICE,
            run: None,
            at: day(id.try_into().unwrap()),
            said: None,
            addresses,
            left_out: Vec::new(),
        },
        in_force: in_force.map(|since| InForce {
            commits: BTreeMap::new(),
            at: day(since),
        }),
    }
}

fn ruled(
    checks: &[(&KeptCheck, &[AddressVerdict])],
    named: &[AddressVerdict],
    today: i64,
) -> (StatementState, Option<u64>, Vec<u64>) {
    let judged: Vec<JudgedCheck<'_>> = checks
        .iter()
        .map(|(kept, verdicts)| JudgedCheck { kept, verdicts })
        .collect();
    let ruling = Ruling::of(&judged, named, day(today));
    let awaits = ruling.awaits.into_iter().map(CheckId::get).collect();
    (ruling.state, ruling.by.map(CheckId::get), awaits)
}

#[test]
fn a_statement_stands_where_the_worst_of_its_addresses_does() {
    use StatementState as State;
    let fees = || address("fees", CheckLevel::Definition);
    let kept = check(1, Some(1), vec![fees(), fees(), fees()]);
    for (verdicts, expected) in [
        ([Held, Held, Held], State::Held),
        ([Held, UNREAD, Held], State::Uncertain),
        ([UNREAD, Held, OTHER], State::Changed),
        ([GONE, OTHER, Held], State::Broken),
    ] {
        let (state, ..) = ruled(&[(&kept, &verdicts)], &[], 2);
        assert_eq!(state, expected, "{verdicts:?}");
    }
}

#[test]
fn what_nobody_checked_is_unconfirmed_unless_something_that_it_names_is_gone() {
    use StatementState::{Broken, Unconfirmed};
    let waiting = check(1, None, vec![address("fees", CheckLevel::Definition)]);
    for (named, expected) in [
        (&[][..], Unconfirmed),
        (&[Held, UNREAD], Unconfirmed),
        (&[Held, GONE], Broken),
    ] {
        assert_eq!(ruled(&[], named, 2), (expected, None, vec![]), "{named:?}");
        let with_one = ruled(&[(&waiting, &[OTHER])], named, 2);
        assert_eq!(with_one, (expected, None, vec![1]), "{named:?}");
    }
}

#[test]
fn a_check_waits_for_a_month_or_until_a_later_one_is_in_force() {
    let fees = || vec![address("fees", CheckLevel::Definition)];
    let [first, second, third] = [1, 2, 3].map(|id| check(id, None, fees()));
    let changed = [OTHER];
    let in_force = check(2, Some(4), fees());
    let all = |middle| {
        [
            (&first, &changed[..]),
            (middle, &changed[..]),
            (&third, &changed[..]),
        ]
    };
    assert_eq!(ruled(&all(&second), &[], 31).2, [3, 2, 1]);
    assert_eq!(ruled(&all(&second), &[], 32).2, [3, 2]);
    assert_eq!(ruled(&all(&in_force), &[], 5).2, [3]);
}

#[test]
fn the_last_check_in_force_decides_unless_the_code_went_back_to_an_earlier_one_as_strict() {
    use CheckLevel::{Definition, Exists, Signature};
    use StatementState as State;
    let of = |level| vec![address("fees", level)];
    let last = |since| check(2, Some(since), of(Definition));
    for (what, earlier, verdict, since, expected) in [
        ("went back", of(Definition), Held, 5, (State::Held, Some(1))),
        (
            "went on",
            of(Definition),
            OTHER,
            5,
            (State::Changed, Some(2)),
        ),
        ("weaker", of(Exists), Held, 5, (State::Changed, Some(2))),
        (
            "weaker by a step",
            of(Signature),
            Held,
            5,
            (State::Changed, Some(2)),
        ),
        (
            "of something else",
            vec![address("rates", Definition)],
            Held,
            5,
            (State::Changed, Some(2)),
        ),
        // The branches were merged the other way round.
        (
            "in force later",
            of(Definition),
            OTHER,
            3,
            (State::Changed, Some(1)),
        ),
    ] {
        let first = check(1, Some(4), earlier);
        let last = last(since);
        let (state, by, _) = ruled(&[(&first, &[verdict]), (&last, &[OTHER])], &[], 6);
        assert_eq!((state, by), expected, "{what}");
    }
}

#[test]
fn a_check_comes_into_force_by_what_a_graph_can_know() {
    for (verdicts, expected) in [
        (&[Held, Held][..], true),
        (&[Held, OUTSIDE], true),
        (&[OUTSIDE], true),
        (&[Held, UNREAD], false),
        (&[Held, OTHER], false),
        (&[GONE], false),
    ] {
        assert_eq!(takes_force(verdicts), expected, "{verdicts:?}");
    }
}
