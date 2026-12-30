//! What a build hands over: an index, and the manifest that says what it was made of.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use prost::Message;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use yw_code_graph::Artifact;
use yw_code_model::answer::Link;
use yw_code_model::evidence::Evidence;

use crate::support::Checkout;

pub fn digest(data: &[u8]) -> String {
    let bytes = Sha256::digest(data);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An index as the program of a build writes it. Its form stands here once more, apart from that of the
/// importer, with the older field for a range.
#[derive(Message)]
pub struct WireIndex {
    #[prost(bytes = "vec", tag = "1")]
    pub metadata: Vec<u8>,
    #[prost(message, repeated, tag = "2")]
    pub documents: Vec<WireDocument>,
}

#[derive(Clone, Message)]
pub struct WireDocument {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(message, repeated, tag = "2")]
    pub occurrences: Vec<WireOccurrence>,
    #[prost(int32, tag = "6")]
    pub encoding: i32,
}

#[derive(Clone, Message)]
pub struct WireOccurrence {
    #[prost(int32, repeated, tag = "1")]
    pub range: Vec<i32>,
    #[prost(string, tag = "2")]
    pub symbol: String,
    #[prost(int32, tag = "3")]
    pub roles: i32,
}

/// The program of a build says nothing of what it counts in.
pub const UNSAID: i32 = 0;
pub const UTF8: i32 = 1;
pub const UTF16: i32 = 2;
pub const UTF32: i32 = 3;
pub const DEFINITION: i32 = 1;

/// The first line in which a word stands, and the nth place of it there, in the units of an encoding.
pub fn occurrence(
    text: &str,
    word: &str,
    nth: usize,
    encoding: i32,
    symbol: &str,
    roles: i32,
) -> WireOccurrence {
    let lines = || text.lines().enumerate();
    let (line, content) = lines().find(|(_, line)| line.contains(word)).unwrap();
    let (at, _) = content.match_indices(word).nth(nth).unwrap();
    let before = &content[..at];
    let start = match encoding {
        UTF16 => before.encode_utf16().count(),
        UTF32 => before.chars().count(),
        _ => before.len(),
    };
    let count = |number: usize| i32::try_from(number).unwrap();
    WireOccurrence {
        range: vec![count(line), count(start), count(start + word.len())],
        symbol: symbol.into(),
        roles,
    }
}

pub fn document(path: &str, encoding: i32, occurrences: Vec<WireOccurrence>) -> WireDocument {
    WireDocument {
        path: path.into(),
        occurrences,
        encoding,
    }
}

/// What a build hands over: the index and the manifest beside it.
pub struct Build {
    pub index: PathBuf,
    pub manifest: PathBuf,
    pub said: Value,
}

impl Build {
    /// Of a program that nobody knows.
    pub fn new(
        checkout: &Checkout,
        name: &str,
        revision: &str,
        documents: &[WireDocument],
    ) -> Self {
        Self::by("x", checkout, name, revision, documents)
    }

    pub fn by(
        indexer: &str,
        checkout: &Checkout,
        name: &str,
        revision: &str,
        documents: &[WireDocument],
    ) -> Self {
        let size = |text: &str, more: usize| u8::try_from(text.len() + more).unwrap();
        let mut metadata = vec![0x12, size(indexer, 5), 0x0a, size(indexer, 0)];
        metadata.extend(indexer.as_bytes());
        // The version `1`, and the root `file:///p`.
        metadata.extend(b"\x12\x011\x1a\x09file:///p");
        let index = WireIndex {
            metadata,
            documents: documents.to_vec(),
        }
        .encode_to_vec();
        let files: BTreeMap<_, _> = documents
            .iter()
            .map(|one| {
                // An index can name a file that is not there.
                let bytes = fs::read(checkout.root.join(&one.path)).unwrap_or_default();
                (one.path.clone(), digest(&bytes))
            })
            .collect();
        let said = json!({
            "revision": revision, "project_root": "file:///p", "build": name, "indexer": indexer,
            "version": "1", "sha256": digest(&index), "files": files,
        });
        let build = Self {
            index: checkout.temp.path().join(format!("{name}.scip")),
            manifest: checkout.temp.path().join(format!("{name}.json")),
            said,
        };
        fs::write(&build.index, index).unwrap();
        build
    }

    pub fn import(&self, checkout: &Checkout) -> yw_code_graph::Result<Artifact> {
        fs::write(&self.manifest, self.said.to_string()).unwrap();
        checkout.graph.import_scip(&self.index, &self.manifest)
    }
}

/// The commits that builds spoke of in the evidence of a link, each with the build.
pub fn builds_of(link: &Link) -> Vec<(&str, &str)> {
    let evidence = link.evidence().iter();
    evidence
        .filter_map(|one| match one {
            Evidence::Build {
                build, revision, ..
            } => Some((build.as_str(), revision.as_str())),
            _ => None,
        })
        .collect()
}
