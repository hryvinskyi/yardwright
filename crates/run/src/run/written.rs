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
        if run.looks.fit(&run.state) {
            Ok(run)
        } else {
            Err(D::Error::custom(format_args!(
                "a run that is {} and a review that its person asked for do not go together",
                run.state.name()
            )))
        }
    }
}
