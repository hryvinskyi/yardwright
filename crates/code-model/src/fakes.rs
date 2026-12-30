//! A graph in memory and a builder of a file's facts, for tests of what reads a graph.

mod facts;
mod graph;
#[cfg(test)]
mod graph_tests;

pub use facts::{BuildError, FactsBuilder, leads_to, segments};
pub use graph::MemoryGraph;
