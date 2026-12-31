//! Lists that a machine tells, no longer than they may be.

use serde::de::Error;
use serde::{Deserialize, Deserializer};

/// Reads a list of `MOST` at most. A longer one is refused rather than cut, as only the machine knows
/// what it would have to say of the rest.
pub(super) fn at_most<'de, const MOST: usize, D, T>(given: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let list = Vec::deserialize(given)?;
    if list.len() > MOST {
        return Err(D::Error::custom(format_args!(
            "it is a list of {MOST} at most"
        )));
    }
    Ok(list)
}
