//! The colours a project gives its labels and itself.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A colour that marks something of a project. The list is closed: each of them can be told apart on
/// a light page and on a dark one.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Colour {
    /// Gray, for what nobody chose a colour for.
    #[default]
    Gray,
    /// Red.
    Red,
    /// Orange.
    Orange,
    /// Green.
    Green,
    /// Teal.
    Teal,
    /// Blue.
    Blue,
    /// Violet.
    Violet,
    /// Pink.
    Pink,
}

/// Why a text is not the name of a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a colour is gray, red, orange, green, teal, blue, violet or pink")]
pub struct ColourError;

impl Colour {
    /// Every colour, in the order they are shown.
    pub const ALL: [Self; 8] = [
        Self::Gray,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Pink,
    ];

    /// The stable name (`gray`, `red`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gray => "gray",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Violet => "violet",
            Self::Pink => "pink",
        }
    }

    /// Parses a colour by its stable name.
    ///
    /// # Errors
    /// [`ColourError`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ColourError> {
        Self::ALL
            .into_iter()
            .find(|colour| colour.as_str() == text)
            .ok_or(ColourError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_colour_is_written_and_read_by_its_name() {
        let names = [
            "gray", "red", "orange", "green", "teal", "blue", "violet", "pink",
        ];
        for (colour, name) in Colour::ALL.into_iter().zip(names) {
            assert_eq!(Colour::parse(name), Ok(colour));
            assert_eq!(serde_json::to_value(colour).unwrap(), name);
        }
        assert_eq!(Colour::parse("#ff0000"), Err(ColourError));
    }
}
