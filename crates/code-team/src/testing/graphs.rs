//! Small programs as graphs in memory.

use yw_code_model::digest::Digest;
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::snapshot::Version;

use super::programs::{facts, path};

/// Paths with their texts, in the language of [`facts`].
pub type Files = &'static [(&'static str, &'static str)];

/// The graph of the files, as that of this version.
pub fn graph(files: Files, version: Version) -> MemoryGraph {
    let facts = files
        .iter()
        .map(|(file, text)| (path(file), facts(file, text)));
    let mut graph = MemoryGraph::of(facts.collect())
        .unwrap()
        .with_version(version);
    for (file, text) in files {
        graph = graph.with_content(&path(file), Digest::of(text.as_bytes()));
    }
    graph
}
