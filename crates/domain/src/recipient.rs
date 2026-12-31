//! Who gets what is published: the name a project gives a server, a shop or a group of customers.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::{as_it_reads, has_control, hides_or_breaks, string_value};

/// The longest name, in characters.
const LONGEST: usize = 100;

/// The name of who gets a publication: 1 to 100 characters on one line, all of them to be seen, with no
/// blank space at the ends (`production`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RecipientName(String);

/// The text is no name of a recipient.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "a recipient's name is 1 to 100 characters on one line, none of them hidden, without blank space at the ends"
)]
pub struct NotARecipient;

impl RecipientName {
    /// Parses a name.
    ///
    /// # Errors
    /// [`NotARecipient`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, NotARecipient> {
        let is_name = !text.is_empty()
            && text.trim() == text
            && text.chars().count() <= LONGEST
            && !has_control(text)
            && !text.chars().any(hides_or_breaks);
        is_name.then(|| Self(text.to_owned())).ok_or(NotARecipient)
    }

    /// Whether a person could take the two names for one, although they are written in different ways.
    pub fn reads_like(&self, other: &Self) -> bool {
        as_it_reads(&self.0) == as_it_reads(&other.0)
    }

    /// The one of the names `in_use` that this is only another spelling of. What goes to the two would be
    /// kept apart, although it is one place that gets it.
    pub fn written_otherwise<'a>(&self, in_use: &'a [Self]) -> Option<&'a Self> {
        if in_use.contains(self) {
            return None;
        }
        in_use.iter().find(|one| one.reads_like(self))
    }
}

string_value!(RecipientName, NotARecipient);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_use_is_told_from_another_spelling_of_it() {
        let name = |text| RecipientName::parse(text).unwrap();
        let in_use = [name("Production"), name("test shop")];
        let known = |text| name(text).written_otherwise(&in_use).cloned();
        assert_eq!(known("production"), Some(name("Production")));
        assert_eq!(known("Production"), None);
        assert_eq!(known("staging"), None);
    }
}
