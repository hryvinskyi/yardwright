//! What is wrong with a document. The rest of it is read all the same.

use std::fmt;

use crate::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub why: FaultKind,
    /// Where it shows.
    pub at: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaultKind {
    /// The first line begins metadata, and no line ends them.
    FrontOpen,
    /// The metadata are no list of keys with values.
    FrontUnreadable(String),
    /// A generated region has no end.
    RegionOpen,
    /// A generated region begins inside another one.
    RegionNested,
    /// A generated region ends that did not begin.
    RegionStray,
    /// Two generated regions are of this kind.
    RegionTwice(String),
}

impl FaultKind {
    pub(crate) const fn is_of_regions(&self) -> bool {
        match self {
            Self::FrontOpen | Self::FrontUnreadable(_) => false,
            Self::RegionOpen | Self::RegionNested | Self::RegionStray | Self::RegionTwice(_) => {
                true
            }
        }
    }
}

impl fmt::Display for FaultKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrontOpen => f.write_str("the metadata have no line --- that ends them"),
            Self::FrontUnreadable(why) => write!(f, "the metadata cannot be read: {why}"),
            Self::RegionOpen => f.write_str("a generated region has no end"),
            Self::RegionNested => f.write_str("a generated region begins inside another one"),
            Self::RegionStray => f.write_str("a generated region ends that did not begin"),
            Self::RegionTwice(kind) => write!(f, "two generated regions are called '{kind}'"),
        }
    }
}
