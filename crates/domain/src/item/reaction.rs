//! What a reader says of a note with one press.

use serde::{Deserialize, Serialize};

use super::error::ItemError;

/// A reaction to a note. A member gives each of them to a note at most once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    /// The reader agrees.
    Agree,
    /// What the note asks for is done.
    Done,
    /// The reader looks at it.
    Looking,
    /// The reader thanks its author.
    Thanks,
}

impl Reaction {
    /// Every reaction, in the order they are shown.
    pub const ALL: [Self; 4] = [Self::Agree, Self::Done, Self::Looking, Self::Thanks];

    /// The stable name (`agree`, `done`, `looking`, `thanks`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agree => "agree",
            Self::Done => "done",
            Self::Looking => "looking",
            Self::Thanks => "thanks",
        }
    }

    /// Parses a reaction by its stable name.
    ///
    /// # Errors
    /// [`ItemError::Reaction`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|reaction| reaction.as_str() == text)
            .ok_or(ItemError::Reaction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reaction_is_written_and_read_by_its_name() {
        let names = ["agree", "done", "looking", "thanks"];
        for (reaction, name) in Reaction::ALL.into_iter().zip(names) {
            assert_eq!(Reaction::parse(name), Ok(reaction));
            assert_eq!(serde_json::to_value(reaction).unwrap(), name);
        }
        assert_eq!(Reaction::parse("Agree"), Err(ItemError::Reaction));
    }
}
