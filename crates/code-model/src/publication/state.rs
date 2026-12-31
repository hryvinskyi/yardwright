//! How a publication moves from its first pack to its end.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Why a publication was turned down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// Something that the snapshot names was not sent.
    Incomplete,
    /// What was sent does not hold together, or is not what was announced.
    Damaged,
    /// The snapshot covers less than was required.
    Coverage,
    /// Another publication of the target was faster.
    Moved,
    /// A reason this version does not know.
    #[serde(other)]
    Other,
}

impl Refusal {
    /// The reason as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Incomplete => "a part of the snapshot was not sent",
            Self::Damaged => "what was sent is not what was announced",
            Self::Coverage => "the snapshot covers less than is required",
            Self::Moved => "the target was published again meanwhile",
            Self::Other => "for a reason this version has no words for",
        }
    }
}

/// Where a publication stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PublicationState {
    /// Its packs are arriving.
    Receiving,
    /// Everything arrived and is being checked.
    Checking,
    /// It is what its target names, or was once.
    Published {
        /// The number it got among the publications of the target.
        generation: u64,
    },
    /// It was turned down.
    Refused {
        /// Why.
        reason: Refusal,
    },
    /// Its publisher gave it up, or never came back to it.
    Abandoned,
    /// A state this version does not know. No step is possible from it.
    #[serde(other)]
    Other,
}

/// A step that the state of a publication does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StateRefused {
    /// It is being checked and takes nothing more.
    #[error("the publication is being checked and takes no more packs")]
    Checking,
    /// Its packs have not been checked.
    #[error("the publication has not been checked yet")]
    NotChecked,
    /// It has ended.
    #[error("the publication has ended")]
    Ended,
}

impl PublicationState {
    /// Whether it has not ended.
    pub const fn is_open(self) -> bool {
        match self {
            Self::Receiving | Self::Checking => true,
            Self::Published { .. } | Self::Refused { .. } | Self::Abandoned | Self::Other => false,
        }
    }

    /// Takes a pack.
    ///
    /// # Errors
    /// [`StateRefused`] when it takes none any more.
    pub const fn receive(self) -> Result<Self, StateRefused> {
        match self {
            Self::Receiving => Ok(Self::Receiving),
            Self::Checking => Err(StateRefused::Checking),
            Self::Published { .. } | Self::Refused { .. } | Self::Abandoned | Self::Other => {
                Err(StateRefused::Ended)
            }
        }
    }

    /// Begins the check. One that was broken off begins again.
    ///
    /// # Errors
    /// [`StateRefused::Ended`] when the publication has ended.
    pub const fn check(self) -> Result<Self, StateRefused> {
        match self {
            Self::Receiving | Self::Checking => Ok(Self::Checking),
            Self::Published { .. } | Self::Refused { .. } | Self::Abandoned | Self::Other => {
                Err(StateRefused::Ended)
            }
        }
    }

    /// Ends it as what its target names.
    ///
    /// # Errors
    /// [`StateRefused`] when it was not checked or has ended.
    pub const fn publish(self, generation: u64) -> Result<Self, StateRefused> {
        match self {
            Self::Receiving => Err(StateRefused::NotChecked),
            Self::Checking => Ok(Self::Published { generation }),
            Self::Published { .. } | Self::Refused { .. } | Self::Abandoned | Self::Other => {
                Err(StateRefused::Ended)
            }
        }
    }

    /// Turns it down.
    ///
    /// # Errors
    /// [`StateRefused::Ended`] when the publication has ended.
    pub const fn refuse(self, reason: Refusal) -> Result<Self, StateRefused> {
        match self {
            Self::Receiving | Self::Checking => Ok(Self::Refused { reason }),
            Self::Published { .. } | Self::Refused { .. } | Self::Abandoned | Self::Other => {
                Err(StateRefused::Ended)
            }
        }
    }

    /// Gives it up.
    ///
    /// # Errors
    /// [`StateRefused::Ended`] when the publication has ended.
    pub const fn abandon(self) -> Result<Self, StateRefused> {
        match self {
            Self::Receiving | Self::Checking => Ok(Self::Abandoned),
            Self::Published { .. } | Self::Refused { .. } | Self::Abandoned | Self::Other => {
                Err(StateRefused::Ended)
            }
        }
    }
}
