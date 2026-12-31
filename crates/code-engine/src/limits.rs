//! How much of a graph one answer may look at and hold.

use crate::error::EngineError;

/// The farthest that a walk goes from its start.
const MOST_DEPTH: u32 = 8;

/// The most definitions of one part of an answer.
const MOST_NODES: u32 = 200;

/// The limits of one part of an answer. Time is no part of them: it comes with the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    depth: u32,
    nodes: usize,
    bytes: usize,
}

impl Limits {
    /// Links are followed `depth` steps away from the start. A part holds at most `nodes`
    /// definitions that the walk came to, at most as many that it starts from, and is at most
    /// `bytes` long as JSON. One thing it holds always, however large that is.
    ///
    /// # Errors
    /// [`EngineError::OutOfBounds`] when the depth or the number of definitions is none that is
    /// admitted.
    pub fn new(depth: u32, nodes: usize, bytes: usize) -> Result<Self, EngineError> {
        if depth > MOST_DEPTH {
            return Err(EngineError::OutOfBounds {
                what: "depth",
                least: 0,
                most: MOST_DEPTH,
            });
        }
        if !u32::try_from(nodes).is_ok_and(|nodes| (1..=MOST_NODES).contains(&nodes)) {
            return Err(EngineError::OutOfBounds {
                what: "number of definitions",
                least: 1,
                most: MOST_NODES,
            });
        }
        Ok(Self {
            depth,
            nodes,
            bytes,
        })
    }

    /// How many steps away from the start links are followed.
    pub const fn depth(&self) -> u32 {
        self.depth
    }

    /// How many definitions a part holds.
    pub const fn nodes(&self) -> usize {
        self.nodes
    }

    /// How long a part is.
    pub const fn bytes(&self) -> usize {
        self.bytes
    }
}
