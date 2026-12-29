//! What a page can want of settings that a machine keeps, whichever they are: to be told them, or to have
//! them be others.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::RunKey;
use crate::item::SendingKey;

/// What is wanted of settings that a `Digest` tells apart and a person types as a `Draft`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case", deny_unknown_fields)]
pub enum MachineWant<Digest, Draft> {
    /// To be told what they are.
    Read {
        /// The key of a change of which the page heard nothing, and which it waits for no more: one that
        /// is not made by now is never made, whoever brings it later.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gives_up: Option<SendingKey>,
    },
    /// To have them be so from now on.
    Change {
        /// The name the page gave to this change, by which the machine makes it once.
        key: SendingKey,
        /// The settings the person was shown.
        seen: Digest,
        /// What they want of them, as they typed it: nobody between the page and the machine can say
        /// that a field cannot be so, so the machine does.
        wanted: Box<Draft>,
        /// The runs the person was told the change stands in the way of, and makes it all the same.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        despite: BTreeSet<RunKey>,
    },
}

impl<Digest, Draft> MachineWant<Digest, Draft> {
    /// The key of the change that is to be made.
    pub const fn change(&self) -> Option<&SendingKey> {
        match self {
            Self::Read { .. } => None,
            Self::Change { key, .. } => Some(key),
        }
    }

    /// The key of the change that a page waits for no more.
    pub const fn gives_up(&self) -> Option<&SendingKey> {
        match self {
            Self::Read { gives_up } => gives_up.as_ref(),
            Self::Change { .. } => None,
        }
    }
}
