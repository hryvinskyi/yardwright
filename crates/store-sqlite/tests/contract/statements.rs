//! The contract of the checks of statements and of the addresses in documents, run against both stores like every
//! other case of the contract.

use super::documents::{NOTE, OTHER, digest, document, put_note, version};
use super::*;

use yw_app::ports::Tx;
use yw_app::records::{CheckFilter, CheckSending, VersionContent};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{CheckId, DocumentId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::repo::RepoId;
use yw_domain::run::RunKey;
use yw_domain::statement::{
    AddressText, CheckLevel, CheckWords, CheckedAddress, CodeProof, InForce, KeptCheck,
    KnownAddress, ParagraphDigest, ProofRules, ProofSource, StatementCheck,
};

contract!(
    a_check_is_kept_as_it_was_made_and_comes_into_force_once,
    checks_are_listed_by_their_paragraphs_from_the_latest_one,
    a_request_makes_one_check_for_its_member_and_key,
    where_an_address_led_first_is_kept,
    what_tells_of_erased_texts_goes_with_them,
    a_record_of_a_statement_that_names_a_missing_one_fails_the_commit,
);

fn paragraph(letter: char) -> ParagraphDigest {
    ParagraphDigest::parse(&letter.to_string().repeat(64)).unwrap()
}

fn written(text: &str) -> AddressText {
    AddressText::parse(text).unwrap()
}

fn commit(text: &str) -> CommitSha {
    CommitSha::parse(text).unwrap()
}

/// A check by Alice of what a note says in its version 801.
fn check(id: u64, paragraph: ParagraphDigest) -> StatementCheck {
    StatementCheck {
        id: CheckId(id),
        document: NOTE,
        paragraph,
        version: VersionId(801),
        by: ALICE,
        run: None,
        at: at(5),
        said: None,
        addresses: Vec::new(),
        left_out: Vec::new(),
    }
}

async fn put_checks(tx: &mut dyn Tx, checks: &[StatementCheck]) {
    for check in checks {
        tx.insert_check(A, check).await.unwrap();
    }
}

async fn a_check_is_kept_as_it_was_made_and_comes_into_force_once(store: Arc<dyn Store>) {
    seed(&store).await;
    let called = CheckedAddress {
        written: written("Fees::total"),
        reaches: Some(written("Rates::of")),
        repo: RepoId::parse("api").unwrap(),
        path: "src/fees.rs".to_owned(),
        symbol: Some("Fees::total".to_owned()),
        commit: commit("abc1"),
        proof: CodeProof {
            level: CheckLevel::Behaviour,
            digest: digest(b"code"),
            files: None,
            rules: ProofRules::parse("rules 1").unwrap(),
        },
        source: ProofSource::Machine,
    };
    let mut file = called.clone();
    (file.reaches, file.symbol) = (None, None);
    file.proof.files = Some(digest(b"file"));
    let whole = StatementCheck {
        run: Some(RunKey::parse("r-1").unwrap()),
        said: Some(CheckWords::parse("Read both.\nThey agree.").unwrap()),
        addresses: vec![called, file],
        left_out: vec![written("tax")],
        ..check(901, paragraph('a'))
    };
    let waiting = check(902, paragraph('a'));
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &document(NOTE, "a.md", 801), "one").await;
    put_checks(tx.as_mut(), &[whole.clone(), waiting.clone()]).await;
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let all = [whole.clone(), waiting.clone()];
    assert_eq!(tx.checks_waiting(A, None, 9).await.unwrap(), all);
    assert_eq!(tx.checks_waiting(A, None, 1).await.unwrap(), all[..1]);
    let after = tx.checks_waiting(A, Some(CheckId(901)), 9).await.unwrap();
    assert_eq!(after, all[1..]);
    assert_eq!(tx.checks_waiting(B, None, 9).await.unwrap(), []);
    let since = |second, name| InForce {
        commits: [(RepoId::parse("api").unwrap(), commit(name))].into(),
        at: at(second),
    };
    for since in [since(7, "abc2"), since(8, "abc3")] {
        tx.put_in_force(A, CheckId(901), &since).await.unwrap();
    }
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let kept = tx.check(A, CheckId(901)).await.unwrap();
    let in_force = Some(since(7, "abc2"));
    assert_eq!(
        kept,
        Some(KeptCheck {
            check: whole,
            in_force
        })
    );
    assert_eq!(tx.checks_waiting(A, None, 9).await.unwrap(), [waiting]);
    assert_eq!(tx.check(B, CheckId(901)).await.unwrap(), None);
}

async fn checks_are_listed_by_their_paragraphs_from_the_latest_one(store: Arc<dyn Store>) {
    seed(&store).await;
    let of_other = StatementCheck {
        document: OTHER,
        version: VersionId(802),
        ..check(904, paragraph('a'))
    };
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &document(NOTE, "a.md", 801), "one").await;
    put_note(tx.as_mut(), A, &document(OTHER, "b.md", 802), "one").await;
    let letters = [(901, 'a'), (903, 'b'), (902, 'a')];
    let checks = letters.map(|(id, letter)| check(id, paragraph(letter)));
    put_checks(tx.as_mut(), &checks).await;
    put_checks(tx.as_mut(), &[of_other]).await;
    let of_a = BTreeSet::from([paragraph('a')]);
    let none = BTreeSet::new();
    let note = Some(NOTE);
    for (document, paragraphs, before, most, expected) in [
        (None, None, None, 9, &[904, 903, 902, 901][..]),
        (note, None, None, 9, &[903, 902, 901]),
        (note, None, Some(903), 1, &[902]),
        (note, Some(&of_a), None, 9, &[902, 901]),
        (None, Some(&of_a), None, 2, &[904, 902]),
        (note, Some(&none), None, 9, &[]),
    ] {
        let filter = CheckFilter {
            document,
            paragraphs,
        };
        let found = tx.checks(A, filter, before.map(CheckId), most).await;
        let found: Vec<u64> = (found.unwrap().iter())
            .map(|kept| kept.check.id.get())
            .collect();
        assert_eq!(found, expected, "{filter:?} {before:?} {most}");
    }
}

fn sending(by: MemberId, check: u64) -> CheckSending {
    CheckSending {
        by,
        key: SendingKey::parse("k-1").unwrap(),
        asked: digest(b"asked"),
        check: CheckId(check),
    }
}

async fn a_request_makes_one_check_for_its_member_and_key(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &document(NOTE, "a.md", 801), "one").await;
    let checks = [901, 902].map(|id| check(id, paragraph('a')));
    put_checks(tx.as_mut(), &checks).await;
    let (alices, bobs) = (sending(ALICE, 901), sending(BOB, 902));
    for one in [&alices, &bobs] {
        tx.insert_check_sending(A, one).await.unwrap();
    }
    let again = tx.insert_check_sending(A, &sending(ALICE, 902)).await;
    assert!(matches!(again, Err(StoreError::Duplicate)), "{again:?}");
    let kept = tx.check_sending(A, ALICE, &alices.key).await.unwrap();
    assert_eq!(kept, Some(alices));
    let other = SendingKey::parse("k-2").unwrap();
    assert_eq!(tx.check_sending(A, ALICE, &other).await.unwrap(), None);
}

fn known(document: DocumentId, text: &str, path: &str) -> KnownAddress {
    KnownAddress {
        document,
        written: written(text),
        repo: RepoId::parse("api").unwrap(),
        path: path.to_owned(),
        symbol: None,
        commit: commit("abc1"),
    }
}

async fn where_an_address_led_first_is_kept(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &document(NOTE, "a.md", 801), "one").await;
    put_note(tx.as_mut(), A, &document(OTHER, "b.md", 802), "one").await;
    let first = known(NOTE, "fees", "src/fees.rs");
    let total = KnownAddress {
        symbol: Some("total".to_owned()),
        ..known(NOTE, "total", "src/fees.rs")
    };
    let in_web = KnownAddress {
        repo: RepoId::parse("web").unwrap(),
        ..known(NOTE, "fees", "src/fees.js")
    };
    let of_other = known(OTHER, "fees", "src/fees.rs");
    let some = [total.clone(), first.clone(), of_other];
    tx.keep_known_addresses(A, &some).await.unwrap();
    let later = [known(NOTE, "fees", "src/charges.rs"), in_web.clone()];
    tx.keep_known_addresses(A, &later).await.unwrap();
    let kept = tx.known_addresses(A, NOTE).await.unwrap();
    assert_eq!(kept, [first, total, in_web]);
}

async fn what_tells_of_erased_texts_goes_with_them(store: Arc<dyn Store>) {
    seed(&store).await;
    let note = document(NOTE, "a.md", 801);
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &note, "one").await;
    put_note(tx.as_mut(), A, &document(OTHER, "b.md", 803), "one").await;
    let second = version(802, &note, Some(801), b"two");
    let text = VersionContent::Text("two".to_owned());
    tx.insert_version(A, &second, text).await.unwrap();
    let of_second = StatementCheck {
        version: VersionId(802),
        ..check(903, paragraph('b'))
    };
    let (gone, still_said) = (check(901, paragraph('b')), check(902, paragraph('a')));
    put_checks(tx.as_mut(), &[gone, still_said, of_second]).await;
    for one in [sending(ALICE, 901), sending(BOB, 902)] {
        tx.insert_check_sending(A, &one).await.unwrap();
    }
    let addresses = [
        known(NOTE, "fees", "src/fees.rs"),
        known(NOTE, "total", "src/fees.rs"),
        known(OTHER, "total", "src/fees.rs"),
    ];
    tx.keep_known_addresses(A, &addresses).await.unwrap();
    let erased = BTreeSet::from([VersionId(801)]);
    let still_said = BTreeSet::from([paragraph('a')]);
    let erase = tx.erase_checks(A, NOTE, &erased, &still_said);
    erase.await.unwrap();
    let still_written = BTreeSet::from([written("fees")]);
    let drop = tx.drop_known_addresses(A, NOTE, &still_written);
    drop.await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let left = tx.checks(A, CheckFilter::default(), None, 9).await.unwrap();
    let left: Vec<u64> = left.iter().map(|kept| kept.check.id.get()).collect();
    assert_eq!(left, [903, 902]);
    let key = SendingKey::parse("k-1").unwrap();
    assert_eq!(tx.check_sending(A, ALICE, &key).await.unwrap(), None);
    assert!(tx.check_sending(A, BOB, &key).await.unwrap().is_some());
    let of_note = tx.known_addresses(A, NOTE).await.unwrap();
    assert_eq!(of_note, addresses[..1]);
    let of_other = tx.known_addresses(A, OTHER).await.unwrap();
    assert_eq!(of_other, addresses[2..]);
}

async fn a_record_of_a_statement_that_names_a_missing_one_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &document(NOTE, "a.md", 801), "one").await;
    tx.commit().await.unwrap();
    let fine = check(901, paragraph('a'));
    for (what, check) in [
        (
            "a document",
            StatementCheck {
                document: OTHER,
                ..fine.clone()
            },
        ),
        (
            "a version",
            StatementCheck {
                version: VersionId(809),
                ..fine.clone()
            },
        ),
        ("a member", StatementCheck { by: DAVE, ..fine }),
    ] {
        let mut tx = store.begin().await.unwrap();
        tx.insert_check(A, &check).await.unwrap();
        assert!(tx.commit().await.is_err(), "{what}");
    }
    let mut tx = store.begin().await.unwrap();
    let of_none = sending(ALICE, 909);
    tx.insert_check_sending(A, &of_none).await.unwrap();
    assert!(tx.commit().await.is_err(), "a check");
    let mut tx = store.begin().await.unwrap();
    let in_none = [known(OTHER, "fees", "src/fees.rs")];
    tx.keep_known_addresses(A, &in_none).await.unwrap();
    assert!(tx.commit().await.is_err(), "a document of an address");
}
