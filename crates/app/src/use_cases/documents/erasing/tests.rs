use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use yw_domain::commit::CommitSha;
use yw_domain::document::ConflictState;
use yw_domain::ids::CheckId;
use yw_domain::repo::RepoId;
use yw_domain::statement::{AddressText, KnownAddress, ParagraphDigest, StatementCheck};

use super::super::restoring::{RestoreDocument, RestoreDocumentInput};
use super::super::testing::{Base, fingerprint, key, refusal};
use super::super::writing::{WriteDocument, WriteDocumentInput};
use super::*;
use crate::ports::Offload;
use crate::records::CheckFilter;

async fn erase(
    base: &Base,
    who: &Actor,
    document: DocumentId,
    versions: &[VersionId],
) -> Result<ErasedTexts, AppError> {
    let input = EraseDocumentTextsInput {
        document: DocumentAt::Id(document),
        versions: versions.iter().copied().collect(),
    };
    let erase = EraseDocumentTexts::new(&base.env.deps);
    erase.execute(who, input).await
}

#[tokio::test]
async fn an_admin_erases_a_text_and_learns_where_it_is_kept_still() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "One, hers\n")
        .await;
    let second = base.document(id).await.head;
    let his = base.write(base.bob(), "a.md", Some(first), "One, his\n");
    let conflict = his.await.unwrap().conflicts.remove(0);
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;
    base.begin("b.md", "One\n").await;
    let versions = base.versions(id).await.len();

    let refused = erase(&base, base.bob(), id, &[first]).await;
    assert!(matches!(refused, Err(AppError::Forbidden)), "{refused:?}");

    let done = erase(&base, base.alice(), id, &[first]).await.unwrap();

    let expected = ErasedTexts {
        erased: BTreeSet::from([first]),
        held_elsewhere: 1,
        conflicts: BTreeSet::from([conflict.id]),
    };
    assert_eq!(done, expected);
    let project = base.env.project;
    let mut tx = base.env.deps.store.read().await.unwrap();
    assert_eq!(tx.version_text(project, first).await.unwrap(), None);
    let next = tx.version_text(project, second).await.unwrap();
    assert_eq!(next.as_deref(), Some("One, hers\n"));
    drop(tx);
    assert_eq!(base.versions(id).await.len(), versions);
    let open = base.conflicts(id).await.remove(0);
    assert!(matches!(open.state, ConflictState::Open(_)));

    let again = erase(&base, base.alice(), id, &[first]).await.unwrap();
    assert_eq!(
        (again.erased, again.conflicts),
        (BTreeSet::new(), done.conflicts)
    );
}

#[tokio::test]
async fn an_erased_file_is_gone_unless_another_version_holds_it() {
    let base = Base::new().await;
    let id = base.begin("a.png", "one").await;
    let first = base.versions(id).await.remove(0);
    base.put_at(base.alice(), id, "b.png").await.unwrap();
    let moved = base.document(id).await.head;
    base.overwrite(base.alice(), "b.png", id, "two").await;
    let digest = first.content.unwrap();
    let file = async || {
        let mut tx = base.env.deps.store.read().await.unwrap();
        tx.document_file(base.env.project, &digest).await.unwrap()
    };

    let done = erase(&base, base.alice(), id, &[first.id]).await.unwrap();
    assert_eq!(done.held_elsewhere, 1);
    assert!(file().await.is_some());

    let done = erase(&base, base.alice(), id, &[moved]).await.unwrap();
    assert_eq!(done.held_elsewhere, 0);
    assert_eq!(file().await, None);
}

#[tokio::test]
async fn a_conflict_that_holds_an_erased_file_is_told() {
    let base = Base::new().await;
    let id = base.begin("a.png", "one").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.png", id, "two").await;
    let second = base.document(id).await.head;
    base.overwrite(base.alice(), "a.png", id, "three").await;
    let sent_again = base.write(base.bob(), "a.png", Some(second), "one");
    let conflict = sent_again.await.unwrap().conflicts.remove(0);

    let done = erase(&base, base.alice(), id, &[first]).await.unwrap();
    assert_eq!(done.conflicts, BTreeSet::from([conflict.id]));
}

/// Erases a version once, while something is worked out beside the store.
struct ErasedMeanwhile {
    erase: EraseDocumentTexts,
    alice: Actor,
    input: Mutex<Option<EraseDocumentTextsInput>>,
}

#[async_trait]
impl Offload for ErasedMeanwhile {
    async fn run(&self, work: Box<dyn FnOnce() + Send>) {
        work();
        let input = self.input.lock().unwrap().take();
        if let Some(input) = input {
            self.erase.execute(&self.alice, input).await.unwrap();
        }
    }
}

#[tokio::test]
async fn what_is_erased_while_somebody_works_with_it_does_not_come_back() {
    for comes_back in [true, false] {
        let base = Base::new().await;
        let id = base.begin("a.md", "One\n").await;
        let first = base.document(id).await.head;
        base.overwrite(base.alice(), "a.md", id, "One, hers\n")
            .await;
        let latest = base.document(id).await.head;
        let meanwhile = ErasedMeanwhile {
            erase: EraseDocumentTexts::new(&base.env.deps),
            alice: base.alice().clone(),
            input: Mutex::new(Some(EraseDocumentTextsInput {
                document: DocumentAt::Id(id),
                versions: BTreeSet::from([first]),
            })),
        };
        let deps = Dependencies {
            offload: Arc::new(meanwhile),
            ..base.env.fakes.dependencies()
        };
        let refused = if comes_back {
            let input = RestoreDocumentInput {
                document: DocumentAt::Id(id),
                from: latest,
                version: Some(first),
                to: None,
                run: None,
            };
            let restore = RestoreDocument::new(&deps);
            refusal(restore.execute(base.bob(), input).await)
        } else {
            let input = WriteDocumentInput {
                document: DocumentAt::Id(id),
                from: Some(first),
                key: key("his"),
                accepts_loss: false,
                run: None,
            };
            let sent = b"One, his\n".to_vec();
            let write = WriteDocument::new(&deps);
            refusal(write.execute(base.bob(), input, sent).await)
        };
        assert_eq!(refused, DocumentRefused::TextErased { version: first });
        assert_eq!(base.document(id).await.head, latest);
        assert_eq!(base.conflicts(id).await, []);
    }
}

#[tokio::test]
async fn the_latest_version_and_those_of_others_are_not_erased_nor_what_is_named_beside_them() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;
    let latest = base.document(id).await.head;
    let other = base.begin("b.md", "Other\n").await;
    let of_other = base.document(other).await.head;
    for (version, code) in [(latest, "version_latest"), (of_other, "version_elsewhere")] {
        let refused = erase(&base, base.alice(), id, &[first, version]).await;
        assert_eq!(refusal(refused).code(), code);
    }
    let unknown = erase(&base, base.alice(), id, &[first, VersionId(u64::MAX)]).await;
    assert!(matches!(unknown, Err(AppError::NotFound(_))), "{unknown:?}");
    let mut tx = base.env.deps.store.read().await.unwrap();
    let text = tx.version_text(base.env.project, first).await.unwrap();
    assert_eq!(text.as_deref(), Some("One\n"));
}

#[tokio::test]
async fn a_check_of_an_erased_paragraph_goes_with_it_and_so_do_its_addresses() {
    let base = Base::new().await;
    let both = "Fees by `Fees::total`.\n\nRates by `Rates::of`.\n";
    let id = base.begin("a.md", both).await;
    let first = base.document(id).await.head;
    let project = base.env.project;
    let mut tx = base.env.deps.store.begin().await.unwrap();
    for (number, written) in [(0, "Fees::total"), (1, "Rates::of")] {
        let digest = fingerprint(both, number).to_string();
        let check = StatementCheck {
            id: CheckId(u64::try_from(number).unwrap() + 1),
            document: id,
            paragraph: ParagraphDigest::parse(&digest).unwrap(),
            version: first,
            by: base.bob().member,
            run: None,
            at: base.env.deps.clock.now(),
            said: None,
            addresses: Vec::new(),
            left_out: Vec::new(),
        };
        tx.insert_check(project, &check).await.unwrap();
        let known = KnownAddress {
            document: id,
            written: AddressText::parse(written).unwrap(),
            repo: RepoId::parse("default").unwrap(),
            path: "src/fees.rs".to_owned(),
            symbol: None,
            commit: CommitSha::parse("aaaa").unwrap(),
        };
        tx.keep_known_addresses(project, &[known]).await.unwrap();
    }
    tx.commit().await.unwrap();
    let left = "Rates by `Rates::of`.\n";
    base.overwrite(base.alice(), "a.md", id, left).await;

    erase(&base, base.alice(), id, &[first]).await.unwrap();

    let mut tx = base.env.deps.store.read().await.unwrap();
    let checks = tx.checks(project, CheckFilter::default(), None, 9).await;
    let checks: Vec<CheckId> = checks.unwrap().iter().map(|kept| kept.check.id).collect();
    assert_eq!(checks, [CheckId(2)]);
    let known = tx.known_addresses(project, id).await.unwrap();
    let known: Vec<&str> = known.iter().map(|known| known.written.as_str()).collect();
    assert_eq!(known, ["Rates::of"]);
}
