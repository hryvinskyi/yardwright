//! The beginnings of definitions, from the texts that were published with a snapshot.

use std::collections::BTreeMap;

use yw_code_model::answer::{Address, Fragment, TextOrigin};
use yw_code_model::digest::Digest;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{SnapshotReads, SnapshotRef};

use crate::error::CodeError;

/// The most definitions of one answer whose texts are given.
const MOST: usize = 8;

/// The most lines of one text.
const MOST_LINES: usize = 12;

/// The most bytes of one text. A generated file may hold all it has on one line.
const MOST_BYTES: usize = 2_000;

/// The snapshots whose texts the caller may see now, by their repositories.
pub(crate) type Shown = BTreeMap<RepositoryId, SnapshotRef>;

/// The first definitions, each with its text where that may be seen.
pub(crate) fn of<'a>(
    addresses: impl IntoIterator<Item = &'a Address>,
    shown: &Shown,
    reads: &dyn SnapshotReads,
) -> Result<Vec<Fragment>, CodeError> {
    let addresses = addresses.into_iter().take(MOST);
    addresses
        .map(|address| {
            let text = match shown.get(&address.repository) {
                Some(snapshot) => reads.text(snapshot, &address.path)?,
                None => None,
            };
            let text = text.and_then(|bytes| beginning_of(address, bytes));
            Ok(Fragment {
                address: address.clone(),
                origin: match text {
                    Some(_) => TextOrigin::Archive,
                    None => TextOrigin::None,
                },
                text,
                local: None,
            })
        })
        .collect()
}

/// The beginning of a definition, when these are the bytes that its address is of.
fn beginning_of(address: &Address, bytes: Vec<u8>) -> Option<String> {
    if Digest::of(&bytes) != address.digest {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    let start = usize::try_from(address.extent.start).ok()?;
    let end = usize::try_from(address.extent.end).ok()?;
    text.get(start..end).map(beginning)
}

/// The beginning of a text, as much of it as an answer shows.
fn beginning(text: &str) -> String {
    let lines: String = text.split_inclusive('\n').take(MOST_LINES).collect();
    let mut told = String::new();
    for letter in lines.trim_end_matches(['\n', '\r']).chars() {
        if told.len() + letter.len_utf8() > MOST_BYTES {
            break;
        }
        told.push(letter);
    }
    told
}
