//! The digests something is known by: evidence, what an item says to do, and a picture.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use yw_domain::ids::FileId;
use yw_domain::item::{AttachedFile, Evidence, EvidenceDigest, FilePlace, ItemState};
use yw_domain::run::order::ItemDigest;

use crate::error::AppError;
use crate::ports::StoreError;

/// The digest of evidence: the lowercase hexadecimal SHA-256 of its text, so the same text given
/// twice is known as the same evidence.
///
/// # Errors
/// [`AppError::Item`] if the digest written is not one the domain reads, which no text yields.
pub(crate) fn digest_of(evidence: &Evidence) -> Result<EvidenceDigest, AppError> {
    Ok(EvidenceDigest::parse(&sha256(evidence.as_str()))?)
}

/// The digest of what an item says to do: its title, its summary, the areas it will probably touch
/// and which of `files` stand on the item itself, since an agent reads those beside the text. A title
/// and an area hold no line break, so the title is the first line and the areas are the second; a
/// summary holds no NUL, so what follows one is the files. No two items that differ in one of the
/// four read the same, and an item without a file reads as its text alone.
///
/// # Errors
/// [`AppError::Store`] if the digest written is not one the domain reads, which no item yields.
pub(crate) fn digest_of_item<'a>(
    item: &ItemState,
    files: impl IntoIterator<Item = &'a AttachedFile>,
) -> Result<ItemDigest, AppError> {
    let areas: Vec<String> = item.areas_hint.iter().map(ToString::to_string).collect();
    let mut text = format!("{}\n{}\n{}", item.title, areas.join(" "), item.summary);
    let own: BTreeSet<FileId> = files
        .into_iter()
        .filter(|file| file.place == FilePlace::Item)
        .map(|file| file.id)
        .collect();
    for id in own {
        let _ = write!(text, "\0{id}");
    }
    ItemDigest::parse(&sha256(&text)).map_err(|error| {
        AppError::Store(StoreError::Corrupt {
            what: format!("item {}: {error}", item.id),
        })
    })
}

/// The SHA-256 of a text or of bytes, in lowercase hexadecimal digits.
pub(crate) fn sha256(content: impl AsRef<[u8]>) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(content) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use yw_domain::area::QualifiedArea;
    use yw_domain::ids::{ItemId, MemberId, NoteId};
    use yw_domain::item::{FileKind, FileName, Summary, Title};

    use super::*;
    use crate::use_cases::testing::Env;

    fn file(id: u64, place: FilePlace) -> AttachedFile {
        AttachedFile {
            id: FileId(id),
            item: ItemId(1),
            place,
            name: FileName::parse("totals.png").unwrap(),
            kind: FileKind::Png,
            size: 640,
            by: MemberId(2),
            at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[tokio::test]
    async fn an_item_reads_otherwise_once_its_title_its_summary_or_its_areas_change() {
        let env = Env::new().await;
        let id = env.item("gh:acme/widgets#42").await;
        let mut tx = env.deps.store.read().await.unwrap();
        let item = tx.item_state(env.project, id).await.unwrap().unwrap();
        let seen = digest_of_item(&item, []).unwrap();
        let changes: [fn(&mut ItemState); 3] = [
            |item| item.title = Title::parse("Sort the bills").unwrap(),
            |item| item.summary = Summary::parse("By date").unwrap(),
            |item| {
                item.areas_hint = BTreeSet::from([QualifiedArea::parse("web:orders").unwrap()]);
            },
        ];
        for (index, change) in changes.into_iter().enumerate() {
            let mut changed = item.clone();
            change(&mut changed);
            assert_ne!(digest_of_item(&changed, []).unwrap(), seen, "{index}");
        }
        assert_eq!(digest_of_item(&item.clone(), []).unwrap(), seen);
    }

    #[tokio::test]
    async fn an_item_reads_otherwise_once_a_file_of_its_own_comes_or_goes() {
        let env = Env::new().await;
        let id = env.item("gh:acme/widgets#42").await;
        let mut tx = env.deps.store.read().await.unwrap();
        let item = tx.item_state(env.project, id).await.unwrap().unwrap();
        let reads = |files: &[AttachedFile]| digest_of_item(&item, files).unwrap();
        let (plan, totals) = (file(21, FilePlace::Item), file(3, FilePlace::Item));
        let one = reads(std::slice::from_ref(&plan));
        let both = reads(&[plan.clone(), totals.clone()]);
        assert_ne!(reads(&[]), one);
        assert_ne!(one, both);
        assert_ne!(one, reads(std::slice::from_ref(&totals)));
        assert_eq!(both, reads(&[totals, plan.clone()]), "in whatever order");
        let on_note = file(30, FilePlace::Note(NoteId(9)));
        assert_eq!(
            one,
            reads(&[plan, on_note]),
            "a file of a note is not the item's"
        );
    }
}
