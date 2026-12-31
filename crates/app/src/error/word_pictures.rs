//! Why a picture for the words said to a run is not taken, or does not go with them.

use thiserror::Error;

use yw_domain::item::SendingKey;
use yw_domain::run::words::WordPictures;

/// Why a picture for the words said to a run is not taken, or does not go with them.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WordPictureRefused {
    /// The run has as many as one may have.
    #[error(
        "the run has {} pictures from you already, the most of one run",
        WordPictures::MOST_OF_RUN
    )]
    TooMany,
    /// The bytes are no picture that words take.
    #[error("what was sent is not a PNG, JPEG, GIF or WebP picture, whatever its name says")]
    NotAPicture,
    /// The words name pictures that they cannot have.
    #[error("{}", gone_sentence(pictures))]
    Gone {
        /// Each of them.
        pictures: Vec<SendingKey>,
    },
}

fn gone_sentence(pictures: &[SendingKey]) -> String {
    let keys: Vec<&str> = pictures.iter().map(SendingKey::as_str).collect();
    let (what, them) = match keys.as_slice() {
        [_] => ("picture", "it"),
        _ => ("pictures", "them"),
    };
    format!(
        "the {what} {} cannot go with these words: removed, or sent with others already; add {them} again",
        keys.join(", ")
    )
}

impl WordPictureRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::TooMany => "too_many_pictures",
            Self::NotAPicture => "not_a_picture",
            Self::Gone { .. } => "picture_gone",
        }
    }
}
