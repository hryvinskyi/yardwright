//! What is answered to a question of the graph, in the one form that every program prints, sends and
//! reads.
//!
//! An answer may come from a newer version than its reader. A value of a closed set that the reader
//! does not know is read as `Other` where the set has one, and otherwise as the member that claims
//! the least; the member says so. A key that the reader does not know is passed over.

mod address;
#[cfg(test)]
mod answer_tests;
mod continuation;
#[cfg(test)]
mod continuation_tests;
mod envelope;
mod exploration;
mod impact;
mod link;
#[cfg(test)]
mod link_tests;
mod said;
mod types;

pub use address::{Address, Node, NodeKey};
pub use continuation::{Continuation, ContinuationRefused, Cursor, Resumption};
pub use envelope::{Answer, Found, Requested};
pub use exploration::{
    Exploration, FoundBy, Fragment, Implementation, LocalDifference, Meaning, PathBetween,
    RelatedTest, Root, TextOrigin, beginning,
};
pub use impact::{Change, ChangeKind, Consumer, DependencyChange, Impact, PairGround, ViewSide};
pub use link::{Link, LinkParts};
pub use said::{Said, SaidOperation};
pub use types::{Location, TypeAnswer, Variant};
