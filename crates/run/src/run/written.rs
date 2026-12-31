//! How a run is written down and read back.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Run;

impl Serialize for Run {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}

/// A run whose fields contradict each other is no run.
impl<'de> Deserialize<'de> for Run {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The fields as they are derived for the type itself, which nothing has compared yet.
        let run = Self::deserialize(deserializer)?;
        let contradicts = if !run.looks.fit(&run.state) {
            "a review that its person asked for"
        } else if !run.turns.fit(&run.state, run.pipeline().steps().len()) || run.is_torn() {
            "the turns of its agent"
        } else {
            return Ok(run);
        };
        Err(D::Error::custom(format_args!(
            "a run that is {} and {contradicts} do not go together",
            run.state.name()
        )))
    }
}

impl Run {
    /// Whether it is to go back while something else is to be done in its tree.
    fn is_torn(&self) -> bool {
        self.going_back().is_some() && (self.bringing.is_some() || self.review_request().is_some())
    }
}
