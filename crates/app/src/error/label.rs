//! Why a label is not saved, and why an item does not get the labels it was to have.

use thiserror::Error;

use yw_domain::label::{LabelName, LabellingRefused, MOST_LABELS, SavingRefused};

use super::{AppError, Missing};

/// Why a label is not saved, or an item does not get the labels it was to have.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LabelRefused {
    /// Another label of the project has the name.
    #[error(
        "the project has a label '{name}' already; give this one another name, or change that one"
    )]
    NameTaken {
        /// The name.
        name: LabelName,
    },
    /// The project has as many as it may.
    #[error("the project has {MOST_LABELS} labels, the most it may have; delete one first")]
    Full,
    /// An item was to get a label the project does not have.
    #[error("{}", unknown_sentence(.name, .labels))]
    Unknown {
        /// The label it was to get.
        name: LabelName,
        /// Those the project has, by name.
        labels: Vec<LabelName>,
    },
    /// The labels an item was to have do not go together.
    #[error("{refused}")]
    OnItem {
        /// What is in the way.
        refused: LabellingRefused,
        /// Whether the item was to be created with them.
        is_new: bool,
    },
}

impl LabelRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NameTaken { .. } => "label_name_taken",
            Self::Full => "labels_full",
            Self::Unknown { .. } => "unknown_label",
            Self::OnItem { .. } => "invalid_request",
        }
    }

    /// Why the label called `name` is not saved in place of the one called `instead_of`.
    pub(crate) fn of(
        refused: SavingRefused,
        name: &LabelName,
        instead_of: Option<&LabelName>,
    ) -> AppError {
        match refused {
            SavingRefused::NameTaken => Self::NameTaken { name: name.clone() }.into(),
            SavingRefused::Full => Self::Full.into(),
            SavingRefused::Gone => {
                AppError::NotFound(Missing::Label(instead_of.unwrap_or(name).clone()))
            }
        }
    }
}

fn unknown_sentence(name: &LabelName, labels: &[LabelName]) -> String {
    if labels.is_empty() {
        return format!("the project has no label '{name}', nor any other; make it first");
    }
    let names: Vec<&str> = labels.iter().map(LabelName::as_str).collect();
    format!(
        "the project has no label '{name}'; make it first, or name one it has: {}",
        names.join(", ")
    )
}
