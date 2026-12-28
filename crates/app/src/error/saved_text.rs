//! Why a text of the caller's is not saved.

use thiserror::Error;

use yw_domain::saved_text::{MOST_TEXTS, SavingRefused, TextName};

use super::{AppError, Missing};

/// Why a text of the caller's is not saved.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SavedTextRefused {
    /// Another text of theirs has the name.
    #[error(
        "you have a saved text '{name}' already; give this one another name, or change that one"
    )]
    NameTaken {
        /// The name.
        name: TextName,
    },
    /// They keep as many as they may.
    #[error("you have {MOST_TEXTS} saved texts, the most a member keeps; delete one first")]
    Full,
}

impl SavedTextRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NameTaken { .. } => "text_name_taken",
            Self::Full => "texts_full",
        }
    }

    /// Why the text called `name` is not saved in place of the one called `instead_of`.
    pub(crate) fn of(
        refused: SavingRefused,
        name: &TextName,
        instead_of: Option<&TextName>,
    ) -> AppError {
        match refused {
            SavingRefused::NameTaken => Self::NameTaken { name: name.clone() }.into(),
            SavingRefused::Full => Self::Full.into(),
            SavingRefused::Gone => {
                AppError::NotFound(Missing::SavedText(instead_of.unwrap_or(name).clone()))
            }
        }
    }
}
