//! The digests a text is known by: evidence, and what an item says to do.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use yw_domain::item::{Evidence, EvidenceDigest, ItemState};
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

/// The digest of what an item says to do: its title, its summary and the areas it will probably
/// touch. A title and an area hold no line break, so the title is the first line, the areas are the
/// second, and no two items that differ in one of the three read the same.
///
/// # Errors
/// [`AppError::Store`] if the digest written is not one the domain reads, which no item yields.
pub fn digest_of_item(item: &ItemState) -> Result<ItemDigest, AppError> {
    let areas: Vec<String> = item.areas_hint.iter().map(ToString::to_string).collect();
    let text = format!("{}\n{}\n{}", item.title, areas.join(" "), item.summary);
    ItemDigest::parse(&sha256(&text)).map_err(|error| {
        AppError::Store(StoreError::Corrupt {
            what: format!("item {}: {error}", item.id),
        })
    })
}

/// The SHA-256 of a text, in lowercase hexadecimal digits.
fn sha256(text: &str) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use yw_domain::area::QualifiedArea;
    use yw_domain::item::{Summary, Title};

    use super::*;
    use crate::use_cases::testing::Env;

    #[tokio::test]
    async fn an_item_reads_otherwise_once_its_title_its_summary_or_its_areas_change() {
        let env = Env::new().await;
        let id = env.item("gh:acme/widgets#42").await;
        let mut tx = env.deps.store.read().await.unwrap();
        let item = tx.item_state(env.project, id).await.unwrap().unwrap();
        let seen = digest_of_item(&item).unwrap();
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
            assert_ne!(digest_of_item(&changed).unwrap(), seen, "{index}");
        }
        assert_eq!(digest_of_item(&item.clone()).unwrap(), seen);
    }
}
